//! 单生产者单消费者（SPSC）定长无锁环。零依赖、零分配、可单测。
//!
//! 为什么不用 `Mutex<Ring>`：播放回调是实时上下文，`try_lock` 失败一次就是整块静音，
//! 主观上就是"偶尔爆一下"。这里让写指针只归解码线程、读指针只归音频回调，
//! 两边用 `Acquire/Release` 交接，回调里再也不会因为锁失败丢样本。
//!
//! 接口约定（违反就是 UB，单测只覆盖正常路径）：
//! - `push` 只允许一个线程调用（解码线程）；
//! - `pop` / `clear` 只允许另一个线程调用（音频回调）；
//! - `flush` 之外的原子量由调用方自己管。
use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicUsize, Ordering};

pub(crate) struct Ring {
    /// 容量是 2 的幂，索引用 `& mask` 取模，避免每次拷贝都做除法。
    data: UnsafeCell<Box<[f32]>>,
    mask: usize,
    /// 自由递增的写序号（不是下标）。差值 = 已用样本数。
    write: AtomicUsize,
    /// 自由递增的读序号。只有消费者写。
    read: AtomicUsize,
}

// 安全性：`data` 的访问被严格分区 —— 生产者只写 `[write, write+n)`，
// 消费者只读 `[read, write)`，两者不重叠；`write` 用 Release 发布，`read` 用 Acquire 观察。
// 这是 SPSC 环的标准论证，`UnsafeCell` 只是为了让 `&self` 能写。
unsafe impl Sync for Ring {}
unsafe impl Send for Ring {}

impl Ring {
    pub(crate) fn new(cap: usize) -> Self {
        let cap = cap.next_power_of_two().max(1024);
        Self {
            data: UnsafeCell::new(vec![0.0f32; cap].into_boxed_slice()),
            mask: cap - 1,
            write: AtomicUsize::new(0),
            read: AtomicUsize::new(0),
        }
    }

    /// 写入一段交错样本，返回实际写入数量（0 = 已满）。仅生产者调用。
    pub(crate) fn push(&self, src: &[f32]) -> usize {
        if src.is_empty() {
            return 0;
        }
        let cap = self.mask + 1;
        let w = self.write.load(Ordering::Relaxed);
        let r = self.read.load(Ordering::Acquire);
        let used = w.wrapping_sub(r);
        if used >= cap {
            return 0;
        }
        let n = src.len().min(cap - used);
        // 安全性：`[w & mask, w & mask + n)` 这段只可能被生产者写。
        let buf = unsafe { (*self.data.get()).as_mut_ptr() };
        let mut done = 0usize;
        let mut idx = w & self.mask;
        while done < n {
            let chunk = (cap - idx).min(n - done);
            unsafe {
                std::ptr::copy_nonoverlapping(src[done..].as_ptr(), buf.add(idx), chunk);
            }
            done += chunk;
            idx = (idx + chunk) & self.mask;
        }
        // Release：保证样本写完再发布新的写序号
        self.write.store(w.wrapping_add(n), Ordering::Release);
        n
    }

    /// 取出一段交错样本，返回实际取出数量（0 = 空）。仅消费者调用。
    pub(crate) fn pop(&self, out: &mut [f32]) -> usize {
        if out.is_empty() {
            return 0;
        }
        let cap = self.mask + 1;
        let r = self.read.load(Ordering::Relaxed);
        let w = self.write.load(Ordering::Acquire);
        let avail = w.wrapping_sub(r);
        if avail == 0 {
            return 0;
        }
        let n = out.len().min(avail);
        // 安全性：`[r & mask, r & mask + n)` 这段只可能被消费者读。
        let buf = unsafe { (*self.data.get()).as_ptr() };
        let mut done = 0usize;
        let mut idx = r & self.mask;
        while done < n {
            let chunk = (cap - idx).min(n - done);
            unsafe {
                std::ptr::copy_nonoverlapping(buf.add(idx), out[done..].as_mut_ptr(), chunk);
            }
            done += chunk;
            idx = (idx + chunk) & self.mask;
        }
        self.read.store(r.wrapping_add(n), Ordering::Release);
        n
    }

    /// 丢弃所有未读样本（切歌 / seek）。仅消费者调用，O(1)。
    pub(crate) fn clear(&self) {
        let w = self.write.load(Ordering::Acquire);
        self.read.store(w, Ordering::Release);
    }
}

/// 按设备参数定容：目标 0.5 秒音频，向上取到 2 的幂，并夹在 64KB–1MB 之间。
///
/// 以前写死 32768 个**样本**：48k/2ch 还有 340ms，192k/2ch 或 5.1 声卡只剩 85ms，
/// 后台随便一次磁盘抖动就欠载——这才是"偶尔卡顿爆音"的底色。
pub(crate) fn capacity_for(rate: u32, ch: u32) -> usize {
    const MIN: usize = 16_384;   // 64KB
    const MAX: usize = 262_144;  // 1MB
    let frames = (rate as usize).saturating_mul(ch.max(1) as usize) / 2;
    frames.next_power_of_two().clamp(MIN, MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capacity_is_bounded_power_of_two() {
        for (rate, ch) in [(44_100u32, 2u32), (48_000, 2), (96_000, 2), (192_000, 2), (48_000, 8)] {
            let c = capacity_for(rate, ch);
            assert!(c.is_power_of_two(), "{rate}/{ch} -> {c}");
            assert!((16_384..=262_144).contains(&c), "{rate}/{ch} -> {c}");
            // 至少 0.25 秒，避免又回到"85ms 缓冲"
            assert!(c as f64 / (rate as f64 * ch as f64) >= 0.25, "{rate}/{ch} -> {c}");
        }
    }

    #[test]
    fn push_pop_roundtrip_wraps_correctly() {
        let r = Ring::new(1024);
        let src: Vec<f32> = (0..700).map(|i| i as f32).collect();
        assert_eq!(r.push(&src), 700);
        let mut out = vec![0.0f32; 300];
        assert_eq!(r.pop(&mut out), 300);
        assert_eq!(out[..3], [0.0, 1.0, 2.0]);
        // 再写会跨过容量尾部，验证环形拼接
        let more: Vec<f32> = (0..600).map(|i| 1000.0 + i as f32).collect();
        assert_eq!(r.push(&more), 600);
        let mut out2 = vec![0.0f32; 1000];
        assert_eq!(r.pop(&mut out2), 1000);
        assert_eq!(out2[0], 300.0);
        assert_eq!(out2[399], 699.0);
        assert_eq!(out2[400], 1000.0);
        assert_eq!(out2[999], 1599.0);
        let mut empty = [0f32; 8];
        assert_eq!(r.pop(&mut empty), 0);
    }

    #[test]
    fn full_ring_reports_zero_and_clear_drops() {
        let r = Ring::new(1024);
        let src = vec![1.0f32; 1000];
        assert_eq!(r.push(&src), 1000);
        assert_eq!(r.push(&src), 24); // 剩下 24 个空位
        assert_eq!(r.push(&src), 0);
        r.clear();
        let mut empty = [0f32; 8];
        assert_eq!(r.pop(&mut empty), 0);
        assert_eq!(r.push(&src), 1000);
    }

    /// 双线程冒烟：消费者收到的样本必须严格递增、不丢不重。
    #[test]
    fn two_threads_do_not_lose_samples() {
        use std::sync::Arc;
        use std::thread;
        let ring = Arc::new(Ring::new(4096));
        let producer = {
            let ring = ring.clone();
            thread::spawn(move || {
                let mut next = 0u32;
                let mut block = [0f32; 128];
                while next < 20_000 {
                    for v in block.iter_mut() {
                        *v = next as f32;
                        next += 1;
                    }
                    let mut off = 0;
                    while off < block.len() {
                        let n = ring.push(&block[off..]);
                        off += n;
                        if n == 0 {
                            std::hint::spin_loop();
                        }
                    }
                }
            })
        };
        let mut got = 0u32;
        let mut buf = [0f32; 97];
        while got < 20_000 {
            let n = ring.pop(&mut buf);
            if n == 0 {
                std::hint::spin_loop();
                continue;
            }
            for &v in &buf[..n] {
                assert_eq!(v, got as f32, "样本顺序必须与生产顺序一致");
                got += 1;
            }
        }
        producer.join().unwrap();
    }
}
