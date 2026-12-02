//! 封面解码：**WIC 流式缩放**（边解码边缩到 160px）+ 磁盘缩略图缓存。
//!
//! 原来的 `GdipLoadImageFromStream` 会把 1500px 原图整张解进内存（≈8.6MB），
//! 峰值直接击穿 10MB 预算。WIC 的 scaler 只读缩放所需的数据块，峰值 ≤0.5MB。
//! 运行期优先读磁盘缓存（160×160×4 = 100KB），首次生成后才走 WIC。
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::mpsc::{Receiver, Sender};

use winapi::ctypes::c_void;
use winapi::shared::guiddef::GUID;
use winapi::shared::wtypesbase::CLSCTX_INPROC_SERVER;
use winapi::um::combaseapi::CoCreateInstance;
use winapi::um::objbase::CoInitialize;
use winapi::um::unknwnbase::IUnknown;
use winapi::um::winnt::GENERIC_READ;
use winapi::um::wincodec::{
    GUID_WICPixelFormat32bppBGRA, IWICBitmapDecoder, IWICBitmapFrameDecode,
    IWICBitmapScaler, IWICFormatConverter, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant,
    WICBitmapPaletteTypeMedianCut, WICDecodeMetadataCacheOnDemand,
};

use crate::render::gfx::{COVER_PX, GdipCreateBitmapFromScan0, GdipDisposeImage};

const TILE_BYTES: usize = COVER_PX as usize * COVER_PX as usize * 4;
/// 磁盘缓存上限：按**字节**算，不再用张数（1500 张 × 100KB 其实是 150MB，和文档承诺的 30MB 差 5 倍）。
const MAX_CACHE_BYTES: u64 = 50 * 1024 * 1024;
/// 内嵌封面搬运用固定缓冲。原实现 `vec![0u8; len]` 最多一次性驻留 6MB，
/// 是峰值内存击穿 10MB 的真正原因（解码本身只占 100KB）。
const COPY_BUF: usize = 64 * 1024;

// CLSID_WICImagingFactory / IID_IWICImagingFactory，直接写常量避免依赖宏生成的符号
const CLSID_FACTORY: GUID = GUID {
    Data1: 0xcacaf262, Data2: 0x9370, Data3: 0x4615,
    Data4: [0xa1, 0x3b, 0x9f, 0x55, 0x39, 0xda, 0x4c, 0x0a],
};
const IID_FACTORY: GUID = GUID {
    Data1: 0xec5ec8a9, Data2: 0xc395, Data3: 0x4314,
    Data4: [0x9c, 0x77, 0x54, 0xd7, 0xa9, 0x35, 0xff, 0x70],
};

pub(crate) struct CoverJob {
    pub(crate) album: usize,
    pub(crate) path: String,
    pub(crate) offset: u64,
    pub(crate) len: u32,
    pub(crate) gen: u64,
}

pub(crate) struct CoverDone {
    pub(crate) album: usize,
    pub(crate) gen: u64,
    pub(crate) pix: Vec<u8>,
}

pub(crate) struct Cover {
    pub(crate) img: *mut c_void,
    /// GdipCreateBitmapFromScan0 borrows this buffer: it must outlive the image
    pub(crate) _pix: Vec<u8>,
    pub(crate) id: usize,
    /// 平均色（解码时顺手算一次），全窗背景渐变用它
    pub(crate) avg: (u8, u8, u8),
}

impl Cover {
    pub(crate) unsafe fn new(pix: Vec<u8>, id: usize) -> Option<Cover> {
        if pix.len() != TILE_BYTES { return None; }
        let mut img: *mut c_void = ptr::null_mut();
        let hr = GdipCreateBitmapFromScan0(COVER_PX, COVER_PX, COVER_PX * 4, 0x0026_200A,
            pix.as_ptr() as *mut u8, &mut img);
        if hr != 0 || img.is_null() { return None; }
        // 平均色：25600 像素一遍累加，约 0.05ms，只在解码时跑一次。
        // 全窗背景渐变靠它，省得每帧再去读位图。
        let (mut sr, mut sg, mut sb) = (0u64, 0u64, 0u64);
        for px in pix.chunks_exact(4) {
            sb += px[0] as u64;
            sg += px[1] as u64;
            sr += px[2] as u64;
        }
        let n = (pix.len() / 4).max(1) as u64;
        let avg = ((sr / n) as u8, (sg / n) as u8, (sb / n) as u8);
        Some(Cover { img, _pix: pix, id, avg })
    }

    /// 绘制封面。宫格卡片宽度就是 `COVER_PX`，这里是 1:1 直出，不做缩放。
    pub(crate) unsafe fn paint(&self, g: *mut c_void, x: f32, y: f32, size: f32, radius: f32) {
        if !self.img.is_null() {
            crate::render::gfx::draw_cover(g, self.img, x, y, size, radius);
        }
    }

    pub(crate) unsafe fn dispose(&mut self) {
        if !self.img.is_null() {
            GdipDisposeImage(self.img);
            self.img = ptr::null_mut();
        }
    }
}

fn cache_dir() -> PathBuf { crate::config::Config::dir().join("thumbs") }

/// `fsize` 是这个音频文件的字节数：文件名不变但内容被替换时，
/// 只靠 (path, offset, len) 会一直命中旧缩略图，必须把文件版本带进 key。
fn cache_path(path: &str, offset: u64, len: u32, fsize: u64) -> PathBuf {
    let mut key = Vec::with_capacity(path.len() + 20);
    key.extend_from_slice(path.as_bytes());
    key.extend_from_slice(&offset.to_le_bytes());
    key.extend_from_slice(&len.to_le_bytes());
    key.extend_from_slice(&fsize.to_le_bytes());
    let mut h: u64 = 14695981039346656037;
    for b in key {
        h ^= b as u64;
        h = h.wrapping_mul(1099511628211);
    }
    cache_dir().join(format!("{:016x}.bin", h))
}

unsafe fn release<T>(p: *mut T) {
    if !p.is_null() { (*(p as *mut IUnknown)).Release(); }
}

/// 用 WIC 把任意格式的图片缩放到 160×160 BGRA。
/// 关键：`IWICBitmapScaler` 边解码边采样，不会先把整张 1500px 图解进内存。
unsafe fn wic_tile(src: &Path) -> Option<Vec<u8>> {
    let mut factory: *mut IWICImagingFactory = ptr::null_mut();
    if CoCreateInstance(&CLSID_FACTORY, ptr::null_mut(), CLSCTX_INPROC_SERVER,
        &IID_FACTORY, &mut factory as *mut _ as *mut *mut c_void) != 0 || factory.is_null() {
        return None;
    }

    let wide: Vec<u16> = src.to_string_lossy().encode_utf16().chain(std::iter::once(0)).collect();
    let mut decoder: *mut IWICBitmapDecoder = ptr::null_mut();
    if (*factory).CreateDecoderFromFilename(wide.as_ptr(), ptr::null(), GENERIC_READ,
        WICDecodeMetadataCacheOnDemand, &mut decoder) != 0 || decoder.is_null() {
        release(factory);
        return None;
    }
    let mut frame: *mut IWICBitmapFrameDecode = ptr::null_mut();
    if (*decoder).GetFrame(0, &mut frame) != 0 || frame.is_null() {
        release(decoder); release(factory);
        return None;
    }

    let mut scaler: *mut IWICBitmapScaler = ptr::null_mut();
    let mut converter: *mut IWICFormatConverter = ptr::null_mut();
    let mut out = vec![0u8; TILE_BYTES];
    let ok = (*factory).CreateBitmapScaler(&mut scaler) == 0 && !scaler.is_null()
        && (*scaler).Initialize(frame as *const _, COVER_PX as u32, COVER_PX as u32,
            WICBitmapInterpolationModeFant) == 0
        && (*factory).CreateFormatConverter(&mut converter) == 0 && !converter.is_null()
        && (*converter).Initialize(scaler as *const _, &GUID_WICPixelFormat32bppBGRA,
            WICBitmapDitherTypeNone, ptr::null(), 0.0, WICBitmapPaletteTypeMedianCut) == 0
        && (*converter).CopyPixels(ptr::null(), (COVER_PX * 4) as u32,
            TILE_BYTES as u32, out.as_mut_ptr()) == 0;

    release(converter);
    release(scaler);
    release(frame);
    release(decoder);
    release(factory);
    if ok { Some(out) } else { None }
}

/// 解码 FLAC 内嵌封面：先查磁盘缓存，未命中才写临时文件走 WIC 缩放解码。
pub(crate) fn decode_cover(path: &str, offset: u64, len: u32) -> Option<Vec<u8>> {
    if len == 0 || len > 6_000_000 { return None; }
    let fsize = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let cache = cache_path(path, offset, len, fsize);
    if let Ok(pix) = fs::read(&cache) {
        if pix.len() == TILE_BYTES { return Some(pix); }
    }

    let dir = cache_dir();
    let _ = fs::create_dir_all(&dir);
    let tmp = dir.join(cache.file_name()?.to_string_lossy().replace(".bin", ".src"));
    // 流式搬运：固定 64KB 缓冲，峰值与封面大小无关（原来是 vec![0u8; len]，最多 6MB）
    {
        let mut f = File::open(path).ok()?;
        f.seek(SeekFrom::Start(offset)).ok()?;
        let mut w = match File::create(&tmp) { Ok(f) => f, Err(_) => return None };
        let mut buf = vec![0u8; COPY_BUF];
        let mut left = len as usize;
        while left > 0 {
            let n = left.min(buf.len());
            if f.read_exact(&mut buf[..n]).is_err() || w.write_all(&buf[..n]).is_err() {
                drop(w);
                let _ = fs::remove_file(&tmp);
                return None;
            }
            left -= n;
        }
    }
    let pix = unsafe { wic_tile(&tmp) };
    let _ = fs::remove_file(&tmp);
    let pix = pix?;
    // 原子落盘：先写临时名再改名，避免读到半张图
    let partial = dir.join(format!("{}.part", cache.file_name()?.to_string_lossy()));
    if let Ok(mut w) = File::create(&partial) {
        if w.write_all(&pix).is_ok() {
            let _ = fs::rename(&partial, &cache);
        }
    }
    Some(pix)
}

/// 启动时惰性清理：按**字节总量**控制，超限从最旧的开始删；临时 `.src` / `.part` 一律清掉。
fn trim_cache() {
    let Ok(rd) = fs::read_dir(cache_dir()) else { return };
    let mut bins: Vec<(Option<std::time::SystemTime>, u64, PathBuf)> = Vec::new();
    let mut total: u64 = 0;
    for e in rd.flatten() {
        let p = e.path();
        let name = p.file_name().unwrap_or_default().to_string_lossy().to_string();
        if name.ends_with(".src") || name.ends_with(".part") {
            let _ = fs::remove_file(&p);
        } else if name.ends_with(".bin") {
            let Ok(md) = e.metadata() else { continue };
            let sz = md.len();
            total += sz;
            bins.push((md.modified().ok(), sz, p));
        }
    }
    if total <= MAX_CACHE_BYTES { return; }
    bins.sort_by(|a, b| a.0.cmp(&b.0));
    for (_, sz, p) in bins {
        if total <= MAX_CACHE_BYTES { break; }
        if fs::remove_file(&p).is_ok() { total = total.saturating_sub(sz); }
    }
}

pub(crate) fn cover_worker(rx: Receiver<CoverJob>, tx: Sender<CoverDone>) {
    unsafe { CoInitialize(ptr::null_mut()); }
    trim_cache();
    while let Ok(job) = rx.recv() {
        let pix = decode_cover(&job.path, job.offset, job.len).unwrap_or_default();
        if tx.send(CoverDone { album: job.album, gen: job.gen, pix }).is_err() { break; }
    }
}
