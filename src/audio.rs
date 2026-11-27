//! 音频引擎：cpal 输出 + symphonia 解码 + 环形缓冲（无 UI / 无 GDI）。
#![allow(unused_imports)]

use std::fs::File;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use symphonia::core::audio::{AudioBufferRef, Signal};
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;



// ---------------------------------------------------------------------------
// Audio: bounded ring, generation-tagged so switches abort stale decodes
// ---------------------------------------------------------------------------
pub(crate) struct Ring { pub(crate) data: Vec<f32>, pub(crate) head: usize, pub(crate) len: usize }

impl Ring {
    pub(crate) fn new(cap: usize) -> Self { Self { data: vec![0.0; cap], head: 0, len: 0 } }
    pub(crate) fn push(&mut self, v: f32) {
        let i = (self.head + self.len) % self.data.len();
        self.data[i] = v;
        self.len += 1;
    }
    pub(crate) fn pop(&mut self) -> Option<f32> {
        if self.len == 0 { return None; }
        let v = self.data[self.head];
        self.head = (self.head + 1) % self.data.len();
        self.len -= 1;
        Some(v)
    }
    pub(crate) fn clear(&mut self) { self.head = 0; self.len = 0; }
}


pub(crate) struct Shared {
    pub(crate) ring: Mutex<Ring>,
    pub(crate) cv: Condvar,
    pub(crate) playing: AtomicBool,
    pub(crate) volume: AtomicU32,
    pub(crate) underruns: AtomicUsize,
    pub(crate) frames_out: AtomicUsize,
    pub(crate) track_start: AtomicUsize,
    pub(crate) gen: AtomicUsize,
}

impl Shared {
    pub(crate) fn push_all(&self, samples: &[f32], gen: usize) -> bool {
        let mut ring = self.ring.lock().unwrap();
        for &s in samples {
            while ring.len == ring.data.len() {
                if self.gen.load(Ordering::Relaxed) != gen { return false; }
                ring = self.cv.wait(ring).unwrap();
            }
            if self.gen.load(Ordering::Relaxed) != gen { return false; }
            ring.push(s);
        }
        self.cv.notify_all();
        true
    }
    pub(crate) fn set_volume(&self, v: f32) { self.volume.store(v.to_bits(), Ordering::Relaxed); }
    pub(crate) fn get_volume(&self) -> f32 { f32::from_bits(self.volume.load(Ordering::Relaxed)) }
}


pub(crate) fn decoder_thread(rx: Receiver<String>, shared: Arc<Shared>) {
    while let Ok(path) = rx.recv() {
        let gen = shared.gen.load(Ordering::Relaxed);
        shared.ring.lock().unwrap().clear();
        shared.cv.notify_all();

        let file = match File::open(&path) { Ok(f) => f, Err(_) => continue };
        let mss = MediaSourceStream::new(Box::new(file), Default::default());
        let mut hint = Hint::new();
        hint.with_extension("flac");
        let probed = match symphonia::default::get_probe().format(
            &hint, mss, &FormatOptions::default(), &MetadataOptions::default()) {
            Ok(p) => p, Err(_) => continue,
        };
        let mut format = probed.format;
        let track = match format.default_track() { Some(t) => t, None => continue };
        let tid = track.id;
        let params = track.codec_params.clone();
        let mut decoder = match symphonia::default::get_codecs()
            .make(&params, &DecoderOptions::default()) { Ok(d) => d, Err(_) => continue };

        loop {
            if shared.gen.load(Ordering::Relaxed) != gen { break; }
            let packet = match format.next_packet() { Ok(p) => p, Err(_) => break };
            if packet.track_id() != tid { continue; }
            let decoded = match decoder.decode(&packet) { Ok(d) => d, Err(_) => continue };
            let chans = decoded.spec().channels.count();
            let mut out = Vec::new();
            match decoded {
                AudioBufferRef::S32(buf) => {
                    let b = buf.as_ref();
                    let frames = b.frames();
                    let planes = b.planes();
                    let planes = planes.planes();
                    out.reserve(frames * chans);
                    for i in 0..frames {
                        for c in 0..chans { out.push(planes[c][i] as f32 / 2_147_483_648.0); }
                    }
                }
                AudioBufferRef::S16(buf) => {
                    let b = buf.as_ref();
                    let frames = b.frames();
                    let planes = b.planes();
                    let planes = planes.planes();
                    out.reserve(frames * chans);
                    for i in 0..frames {
                        for c in 0..chans { out.push(planes[c][i] as f32 / 32_768.0); }
                    }
                }
                AudioBufferRef::F32(buf) => {
                    let b = buf.as_ref();
                    let frames = b.frames();
                    let planes = b.planes();
                    let planes = planes.planes();
                    out.reserve(frames * chans);
                    for i in 0..frames {
                        for c in 0..chans { out.push(planes[c][i]); }
                    }
                }
                _ => continue,
            }
            if !shared.push_all(&out, gen) { break; }
        }
    }
}


pub(crate) struct Audio { pub(crate) shared: Arc<Shared>, pub(crate) tx: Sender<String> }


pub(crate) fn start_audio() -> Audio {
    let shared = Arc::new(Shared {
        ring: Mutex::new(Ring::new(16_384)),
        cv: Condvar::new(),
        playing: AtomicBool::new(false),
        volume: AtomicU32::new(0.8f32.to_bits()),
        underruns: AtomicUsize::new(0),
        frames_out: AtomicUsize::new(0),
        track_start: AtomicUsize::new(0),
        gen: AtomicUsize::new(0),
    });

    let host = cpal::default_host();
    if let Some(device) = host.default_output_device() {
        let cfg = cpal::StreamConfig {
            channels: 2, sample_rate: 44_100, buffer_size: cpal::BufferSize::Default,
        };
        let cb = shared.clone();
        let callback = move |data: &mut [f32], _: &cpal::OutputCallbackInfo| {
            let vol = cb.get_volume();
            let playing = cb.playing.load(Ordering::Relaxed);
            let mut ring = cb.ring.lock().unwrap();
            for s in data.iter_mut() {
                if playing {
                    if let Some(v) = ring.pop() {
                        *s = v * vol;
                        cb.frames_out.fetch_add(1, Ordering::Relaxed);
                    } else {
                        *s = 0.0;
                        cb.underruns.fetch_add(1, Ordering::Relaxed);
                    }
                } else { *s = 0.0; }
            }
            if !data.is_empty() { cb.cv.notify_all(); }
        };
        let err_fn = |e| eprintln!("audio error: {e}");
        if let Ok(stream) = device.build_output_stream(cfg, callback, err_fn, None) {
            let _ = stream.play();
            Box::leak(Box::new(stream));
        }
    }

    let (tx, rx) = channel::<String>();
    let d = shared.clone();
    thread::spawn(move || decoder_thread(rx, d));
    Audio { shared, tx }
}
