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
    GUID_WICPixelFormat32bppBGRA, IWICBitmapClipper, IWICBitmapDecoder, IWICBitmapFrameDecode,
    IWICBitmapScaler, IWICFormatConverter, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant,
    WICBitmapPaletteTypeMedianCut, WICDecodeMetadataCacheOnDemand, WICRect,
};

use crate::render::gfx::{GdipCreateBitmapFromScan0, GdipDisposeImage};

/// 单张瓦片字节数：160px 封面 100KB。
fn tile_bytes(px: i32) -> usize { px as usize * px as usize * 4 }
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
    pub(crate) album: u64,
    pub(crate) path: String,
    pub(crate) offset: u64,
    pub(crate) len: u32,
    pub(crate) gen: u64,
    /// 目标边长：160 = 底栏/沉浸/专辑页，40 = 列表行
    pub(crate) px: i32,
}

pub(crate) struct CoverDone {
    pub(crate) album: u64,
    pub(crate) gen: u64,
    pub(crate) px: i32,
    pub(crate) pix: Vec<u8>,
}

pub(crate) struct Cover {
    pub(crate) img: *mut c_void,
    /// GdipCreateBitmapFromScan0 borrows this buffer: it must outlive the image
    pub(crate) _pix: Vec<u8>,
    pub(crate) id: usize,
    /// 源图边长（160 / 40），绘制时按它换算源矩形
    pub(crate) px: i32,
}

impl Cover {
    pub(crate) unsafe fn new(pix: Vec<u8>, id: usize, px: i32) -> Option<Cover> {
        if pix.len() != tile_bytes(px) { return None; }
        let mut img: *mut c_void = ptr::null_mut();
        let hr = GdipCreateBitmapFromScan0(px, px, px * 4, 0x0026_200A,
            pix.as_ptr() as *mut u8, &mut img);
        if hr != 0 || img.is_null() { return None; }
        Some(Cover { img, _pix: pix, id, px })
    }

    /// 绘制封面并沿边缘盖一圈所在表面色的遮罩环，遮住缩放/圆角锯齿。
    #[allow(clippy::too_many_arguments)]
    pub(crate) unsafe fn paint_on(&self, g: *mut c_void, x: f32, y: f32,
                                  size: f32, radius: f32, ring: u32) {
        if !self.img.is_null() {
            crate::render::gfx::draw_cover_on(g, self.img, self.px, x, y, size, radius, ring);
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
fn cache_path(path: &str, offset: u64, len: u32, fsize: u64, px: i32) -> PathBuf {
    let mut key = Vec::with_capacity(path.len() + 24);
    key.extend_from_slice(path.as_bytes());
    key.extend_from_slice(&offset.to_le_bytes());
    key.extend_from_slice(&len.to_le_bytes());
    key.extend_from_slice(&fsize.to_le_bytes());
    key.extend_from_slice(&px.to_le_bytes());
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
unsafe fn wic_tile(src: &Path, px: i32) -> Option<Vec<u8>> {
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
    let mut clipper: *mut IWICBitmapClipper = ptr::null_mut();
    let bytes = tile_bytes(px);
    let mut out = vec![0u8; bytes];
    // 非正方形封面：先取中心最大正方形，再缩放到 px，避免被直接拉伸变形
    let mut fw: u32 = 0;
    let mut fh: u32 = 0;
    let sz_ok = (*frame).GetSize(&mut fw, &mut fh) == 0 && fw > 0 && fh > 0;
    let mut src: *const _ = frame as *const _;
    let mut has_clip = false;
    if sz_ok && fw != fh {
        let side = fw.min(fh);
        let rect = WICRect {
            X: ((fw - side) / 2) as i32,
            Y: ((fh - side) / 2) as i32,
            Width: side as i32,
            Height: side as i32,
        };
        if (*factory).CreateBitmapClipper(&mut clipper) == 0 && !clipper.is_null()
            && (*clipper).Initialize(frame as *const _, &rect) == 0 {
            src = clipper as *const _;
            has_clip = true;
        }
    }
    let ok = (*factory).CreateBitmapScaler(&mut scaler) == 0 && !scaler.is_null()
        && (*scaler).Initialize(src, px as u32, px as u32,
            WICBitmapInterpolationModeFant) == 0
        && (*factory).CreateFormatConverter(&mut converter) == 0 && !converter.is_null()
        && (*converter).Initialize(scaler as *const _, &GUID_WICPixelFormat32bppBGRA,
            WICBitmapDitherTypeNone, ptr::null(), 0.0, WICBitmapPaletteTypeMedianCut) == 0
        && (*converter).CopyPixels(ptr::null(), (px * 4) as u32,
            bytes as u32, out.as_mut_ptr()) == 0;

    release(converter);
    release(scaler);
    if has_clip { release(clipper); }
    release(frame);
    release(decoder);
    release(factory);
    if ok { Some(out) } else { None }
}

/// 根据图片魔数选扩展名：WIC 的 `CreateDecoderFromFilename` 依赖扩展名选择解码器，
/// 旧实现把内嵌图临时文件一律写成 `.src`，很多机器上直接解码失败（封面不显示）。
fn image_ext(h: &[u8]) -> &'static str {
    if h.len() >= 3 && h[0] == 0xFF && h[1] == 0xD8 && h[2] == 0xFF {
        "jpg"
    } else if h.starts_with(b"\x89PNG\r\n\x1a\n") {
        "png"
    } else if h.starts_with(b"GIF8") {
        "gif"
    } else if h.starts_with(b"BM") {
        "bmp"
    } else if h.starts_with(&[0x49, 0x49, 0x2A, 0x00]) || h.starts_with(&[0x4D, 0x4D, 0x00, 0x2A]) {
        "tif"
    } else if h.len() >= 12 && &h[0..4] == b"RIFF" && &h[8..12] == b"WEBP" {
        "webp"
    } else {
        "jpg"
    }
}

/// 解码内嵌封面：先查磁盘缓存，未命中才写临时文件走 WIC 缩放解码。
pub(crate) fn decode_cover(path: &str, offset: u64, len: u32, px: i32) -> Option<Vec<u8>> {
    if len == 0 || len > 6_000_000 { return None; }
    let fsize = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let cache = cache_path(path, offset, len, fsize, px);
    if let Ok(pix) = fs::read(&cache) {
        if pix.len() == tile_bytes(px) { return Some(pix); }
    }

    let dir = cache_dir();
    let _ = fs::create_dir_all(&dir);
    let hash = cache.file_name()?.to_string_lossy().replace(".bin", "");
    let tmp = dir.join(format!("{hash}.tmp"));
    // 流式搬运：固定 64KB 缓冲，峰值与封面大小无关（原来是 vec![0u8; len]，最多 6MB）
    let mut head = [0u8; 16];
    let mut head_n = 0usize;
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
            if head_n < head.len() {
                let take = (head.len() - head_n).min(n);
                head[head_n..head_n + take].copy_from_slice(&buf[..take]);
                head_n += take;
            }
            left -= n;
        }
    }
    let ext = image_ext(&head[..head_n]);
    let tmp_ext = dir.join(format!("{hash}.tmp.{ext}"));
    if fs::rename(&tmp, &tmp_ext).is_err() {
        let _ = fs::remove_file(&tmp);
        return None;
    }
    let pix = unsafe { wic_tile(&tmp_ext, px) };
    let _ = fs::remove_file(&tmp_ext);
    let pix = pix?;
    // 原子落盘：先写临时名再改名，避免读到半张图
    let partial = dir.join(format!("{hash}.part"));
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
        if !name.ends_with(".bin") {
            // 临时源文件 / 半成品 / 旧版残留 `.src` 一律清掉
            let _ = fs::remove_file(&p);
        } else {
            let Ok(md) = e.metadata() else { continue };
            let sz = md.len();
            total += sz;
            bins.push((md.modified().ok(), sz, p));
        }
    }
    if total <= MAX_CACHE_BYTES { return; }
    bins.sort_by_key(|a| a.0);
    for (_, sz, p) in bins {
        if total <= MAX_CACHE_BYTES { break; }
        if fs::remove_file(&p).is_ok() { total = total.saturating_sub(sz); }
    }
}

pub(crate) fn cover_worker(rx: Receiver<CoverJob>, tx: Sender<CoverDone>) {
    unsafe { CoInitialize(ptr::null_mut()); }
    trim_cache();
    while let Ok(job) = rx.recv() {
        let pix = decode_cover(&job.path, job.offset, job.len, job.px).unwrap_or_default();
        if tx.send(CoverDone { album: job.album, gen: job.gen, px: job.px, pix }).is_err() { break; }
    }
}

#[cfg(test)]
mod tests {
    use super::image_ext;

    #[test]
    fn sniff_common_cover_formats() {
        assert_eq!(image_ext(&[0xFF, 0xD8, 0xFF, 0xE0]), "jpg");
        assert_eq!(image_ext(b"\x89PNG\r\n\x1a\n"), "png");
        assert_eq!(image_ext(b"BM...."), "bmp");
        assert_eq!(image_ext(b"GIF89a"), "gif");
        assert_eq!(image_ext(b"RIFF\0\0\0\0WEBPVP8"), "webp");
    }
}
