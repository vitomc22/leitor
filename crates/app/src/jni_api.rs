//! Ponte JNI para o app Android nativo em Kotlin (br.leitor.engine.NativeEngine).

use std::ffi::c_void;
use std::os::fd::FromRawFd;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use anyhow::{anyhow, Result};
use core_text::Rect;
use jni::objects::{GlobalRef, JByteArray, JFloatArray, JLongArray, JObject, JString, JValue};
use jni::sys::{jboolean, jfloat, jint, jlong};
use jni::{JNIEnv, JavaVM};

use crate::shared::{HostCallbacks, Paths};
use crate::Engine;

#[repr(C)]
struct AndroidBitmapInfo {
    width: u32,
    height: u32,
    stride: u32,
    format: i32,
    flags: u32,
}

#[link(name = "jnigraphics")]
extern "C" {
    fn AndroidBitmap_getInfo(env: *mut jni::sys::JNIEnv, jbitmap: jni::sys::jobject, info: *mut AndroidBitmapInfo) -> i32;
    fn AndroidBitmap_lockPixels(env: *mut jni::sys::JNIEnv, jbitmap: jni::sys::jobject, addr_ptr: *mut *mut c_void) -> i32;
    fn AndroidBitmap_unlockPixels(env: *mut jni::sys::JNIEnv, jbitmap: jni::sys::jobject) -> i32;
}

static ENGINE: OnceLock<Arc<Engine>> = OnceLock::new();

struct AndroidHost {
    vm: JavaVM,
    bridge: GlobalRef,
}

impl AndroidHost {
    fn with_env<R>(&self, f: impl FnOnce(&mut JNIEnv, &JObject) -> Result<R>) -> Result<R> {
        let mut env = self.vm.attach_current_thread().map_err(|e| anyhow!("attach: {e}"))?;
        let r = f(&mut env, self.bridge.as_obj());
        if env.exception_check().unwrap_or(false) {
            let _ = env.exception_describe();
            let _ = env.exception_clear();
            return Err(anyhow!("exceção JVM"));
        }
        r
    }
}

impl HostCallbacks for AndroidHost {
    fn open_uri(&self, uri: &str) -> Result<std::fs::File> {
        let fd = self.with_env(|env, b| {
            let s = env.new_string(uri)?;
            Ok(env
                .call_method(b, "openFd", "(Ljava/lang/String;)I", &[JValue::Object(&s)])?
                .i()?)
        })?;
        if fd < 0 {
            return Err(anyhow!("não foi possível reabrir o PDF (permissão perdida?)"));
        }
        Ok(unsafe { std::fs::File::from_raw_fd(fd) })
    }

    fn on_event(&self, json: &str) {
        let _ = self.with_env(|env, b| {
            let s = env.new_string(json)?;
            env.call_method(b, "onNativeEvent", "(Ljava/lang/String;)V", &[JValue::Object(&s)])?;
            Ok(())
        });
    }

    fn on_service(&self, title: &str, pct: i32, state: i32) {
        let _ = self.with_env(|env, b| {
            let s = env.new_string(title)?;
            env.call_method(
                b,
                "onServiceState",
                "(Ljava/lang/String;II)V",
                &[JValue::Object(&s), JValue::Int(pct), JValue::Int(state)],
            )?;
            Ok(())
        });
    }
}

fn eng() -> Result<&'static Arc<Engine>> {
    ENGINE.get().ok_or_else(|| anyhow!("NativeEngine não inicializado"))
}

fn jstr(env: &mut JNIEnv, s: &JString) -> String {
    if s.is_null() {
        return String::new();
    }
    env.get_string(s).map(Into::into).unwrap_or_default()
}

fn to_jstring<'a>(env: &mut JNIEnv<'a>, s: &str) -> JString<'a> {
    env.new_string(s).unwrap_or_else(|_| env.new_string("").unwrap())
}

fn err_json(e: anyhow::Error) -> String {
    log::error!("jni: {e:#}");
    serde_json::json!({ "error": format!("{e:#}") }).to_string()
}

#[no_mangle]
pub extern "system" fn Java_br_leitor_engine_NativeEngine_nativeInit<'a>(
    mut env: JNIEnv<'a>,
    _cls: JObject<'a>,
    bridge: JObject<'a>,
    files_dir: JString<'a>,
    external_dir: JString<'a>,
) -> JString<'a> {
    android_logger::init_once(
        android_logger::Config::default()
            .with_tag("leitor")
            .with_max_level(log::LevelFilter::Info),
    );
    std::panic::set_hook(Box::new(|p| log::error!("PANIC: {p}")));

    if ENGINE.get().is_some() {
        return to_jstring(&mut env, "ok");
    }
    let data = PathBuf::from(jstr(&mut env, &files_dir));
    let ext_s = jstr(&mut env, &external_dir);
    let external = (!ext_s.is_empty()).then(|| PathBuf::from(ext_s));
    let paths = Paths::new(data, external, None);

    let res = (|| -> Result<()> {
        let vm = env.get_java_vm()?;
        let global = env.new_global_ref(bridge)?;
        let host = Arc::new(AndroidHost { vm, bridge: global });
        let e = Engine::start(paths, host)?;
        let _ = ENGINE.set(Arc::new(e));
        Ok(())
    })();

    match res {
        Ok(()) => to_jstring(&mut env, "ok"),
        Err(e) => {
            log::error!("nativeInit: {e:#}");
            to_jstring(&mut env, &format!("err:{e:#}"))
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_br_leitor_engine_NativeEngine_nativeSetAssetsReady(
    _env: JNIEnv,
    _cls: JObject,
    ready: jboolean,
) {
    if let Ok(e) = eng() {
        e.set_assets_ready(ready != 0);
    }
}

#[no_mangle]
pub extern "system" fn Java_br_leitor_engine_NativeEngine_nativeSetBattery(
    _env: JNIEnv,
    _cls: JObject,
    level: jint,
    charging: jboolean,
) {
    if let Ok(e) = eng() {
        e.set_battery(level, charging != 0);
    }
}

#[no_mangle]
pub extern "system" fn Java_br_leitor_engine_NativeEngine_nativeSetBatteryGuard(
    _env: JNIEnv,
    _cls: JObject,
    enabled: jboolean,
) {
    if let Ok(e) = eng() {
        e.set_battery_guard(enabled != 0);
    }
}

#[no_mangle]
pub extern "system" fn Java_br_leitor_engine_NativeEngine_nativeImportBook<'a>(
    mut env: JNIEnv<'a>,
    _cls: JObject<'a>,
    fd: jint,
    uri: JString<'a>,
    display_name: JString<'a>,
) -> JString<'a> {
    let uri_s = jstr(&mut env, &uri);
    let name_s = jstr(&mut env, &display_name);
    let file = unsafe { std::fs::File::from_raw_fd(fd) };
    let out = eng()
        .and_then(|e| e.import_book(file, &uri_s, &name_s))
        .map(|v| v.to_string())
        .unwrap_or_else(err_json);
    to_jstring(&mut env, &out)
}

#[no_mangle]
pub extern "system" fn Java_br_leitor_engine_NativeEngine_nativeListBooks<'a>(
    mut env: JNIEnv<'a>,
    _cls: JObject<'a>,
) -> JString<'a> {
    let out = eng()
        .and_then(|e| e.list_books())
        .map(|v| v.to_string())
        .unwrap_or_else(|e| {
            log::error!("listBooks: {e:#}");
            "[]".into()
        });
    to_jstring(&mut env, &out)
}

#[no_mangle]
pub extern "system" fn Java_br_leitor_engine_NativeEngine_nativeOpenBook<'a>(
    mut env: JNIEnv<'a>,
    _cls: JObject<'a>,
    book_id: jlong,
) -> JString<'a> {
    let out = eng()
        .and_then(|e| e.open_book(book_id))
        .map(|v| v.to_string())
        .unwrap_or_else(err_json);
    to_jstring(&mut env, &out)
}

#[no_mangle]
pub extern "system" fn Java_br_leitor_engine_NativeEngine_nativeDeleteBook(
    _env: JNIEnv,
    _cls: JObject,
    book_id: jlong,
) {
    if let Err(e) = eng().and_then(|e| e.delete_book(book_id)) {
        log::error!("deleteBook: {e:#}");
    }
}

#[no_mangle]
pub extern "system" fn Java_br_leitor_engine_NativeEngine_nativeUpdateBookMeta<'a>(
    mut env: JNIEnv<'a>,
    _cls: JObject<'a>,
    book_id: jlong,
    title: JString<'a>,
    author: JString<'a>,
) {
    let t = jstr(&mut env, &title);
    let a = jstr(&mut env, &author);
    if let Err(e) = eng().and_then(|e| e.update_book_meta(book_id, &t, &a)) {
        log::error!("updateBookMeta: {e:#}");
    }
}

#[no_mangle]
pub extern "system" fn Java_br_leitor_engine_NativeEngine_nativeGetCover<'a>(
    env: JNIEnv<'a>,
    _cls: JObject<'a>,
    book_id: jlong,
) -> JByteArray<'a> {
    match eng().and_then(|e| e.get_cover(book_id)) {
        Ok(Some(bytes)) => env.byte_array_from_slice(&bytes).unwrap_or_default(),
        _ => JByteArray::default(),
    }
}

#[no_mangle]
pub extern "system" fn Java_br_leitor_engine_NativeEngine_nativeSetCover<'a>(
    mut env: JNIEnv<'a>,
    _cls: JObject<'a>,
    book_id: jlong,
    bytes: JByteArray<'a>,
    kind: JString<'a>,
) {
    let k = jstr(&mut env, &kind);
    if let Ok(vec) = env.convert_byte_array(&bytes) {
        if let Err(e) = eng().and_then(|e| e.set_cover(book_id, &vec, &k)) {
            log::error!("setCover: {e:#}");
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_br_leitor_engine_NativeEngine_nativeSetCurrentPage(
    _env: JNIEnv,
    _cls: JObject,
    book_id: jlong,
    page: jint,
) {
    if let Err(e) = eng().and_then(|e| e.set_current_page(book_id, page.max(0) as u32)) {
        log::error!("setCurrentPage: {e:#}");
    }
}

#[no_mangle]
pub extern "system" fn Java_br_leitor_engine_NativeEngine_nativeSetViewMode<'a>(
    mut env: JNIEnv<'a>,
    _cls: JObject<'a>,
    book_id: jlong,
    mode: JString<'a>,
) {
    let m = jstr(&mut env, &mode);
    if let Err(e) = eng().and_then(|e| e.set_view_mode(book_id, &m)) {
        log::error!("setViewMode: {e:#}");
    }
}

#[no_mangle]
pub extern "system" fn Java_br_leitor_engine_NativeEngine_nativeGetPageBounds<'a>(
    env: JNIEnv<'a>,
    _cls: JObject<'a>,
    book_id: jlong,
    page: jint,
    auto_crop: jboolean,
) -> JFloatArray<'a> {
    let bounds = eng()
        .and_then(|e| e.page_bounds(book_id, page.max(0) as u32, auto_crop != 0))
        .unwrap_or([0.0, 0.0, 595.0, 842.0, 595.0, 842.0]);
    let arr = env.new_float_array(6).unwrap();
    let _ = env.set_float_array_region(&arr, 0, &bounds);
    arr
}

#[no_mangle]
pub extern "system" fn Java_br_leitor_engine_NativeEngine_nativeRenderPdfPage<'a>(
    mut env: JNIEnv<'a>,
    _cls: JObject<'a>,
    book_id: jlong,
    page: jint,
    width_px: jint,
    theme: jint,
    contrast: jint,
    thicken: jboolean,
    whiten: jboolean,
    auto_crop: jboolean,
    bitmap_out: JObject<'a>,
) -> JString<'a> {
    let res = eng().and_then(|e| {
        let (w, h, rgba, meta) = e.render_pdf_page_rgba(
            book_id,
            page.max(0) as u32,
            width_px.max(64) as u32,
            theme,
            contrast,
            thicken != 0,
            whiten != 0,
            auto_crop != 0,
        )?;
        let raw_env = env.get_raw();
        let raw_bmp = bitmap_out.as_raw();
        let mut info = AndroidBitmapInfo {
            width: 0,
            height: 0,
            stride: 0,
            format: 0,
            flags: 0,
        };
        if unsafe { AndroidBitmap_getInfo(raw_env, raw_bmp, &mut info) } != 0 {
            return Err(anyhow!("AndroidBitmap_getInfo falhou"));
        }
        let mut ptr: *mut c_void = std::ptr::null_mut();
        if unsafe { AndroidBitmap_lockPixels(raw_env, raw_bmp, &mut ptr) } != 0 || ptr.is_null() {
            return Err(anyhow!("AndroidBitmap_lockPixels falhou"));
        }
        let copy_h = (h as usize).min(info.height as usize);
        let copy_w = (w as usize).min(info.width as usize);
        let src_stride = (w as usize) * 4;
        let dst_stride = info.stride as usize;
        let dst_bytes = unsafe { std::slice::from_raw_parts_mut(ptr as *mut u8, dst_stride * info.height as usize) };
        for y in 0..copy_h {
            let s0 = y * src_stride;
            let d0 = y * dst_stride;
            dst_bytes[d0..d0 + copy_w * 4].copy_from_slice(&rgba[s0..s0 + copy_w * 4]);
        }
        unsafe { AndroidBitmap_unlockPixels(raw_env, raw_bmp) };
        Ok(meta.to_string())
    });
    let out = res.unwrap_or_else(err_json);
    to_jstring(&mut env, &out)
}

#[no_mangle]
pub extern "system" fn Java_br_leitor_engine_NativeEngine_nativeRenderPdfCropPng<'a>(
    env: JNIEnv<'a>,
    _cls: JObject<'a>,
    book_id: jlong,
    page: jint,
    x0: jfloat,
    y0: jfloat,
    x1: jfloat,
    y1: jfloat,
    width_px: jint,
    theme: jint,
) -> JByteArray<'a> {
    let r = Rect::new(x0, y0, x1, y1);
    match eng().and_then(|e| e.render_pdf_crop_png(book_id, page.max(0) as u32, r, width_px.max(64) as u32, theme)) {
        Ok(bytes) => env.byte_array_from_slice(&bytes).unwrap_or_default(),
        Err(e) => {
            log::error!("renderPdfCropPng: {e:#}");
            JByteArray::default()
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_br_leitor_engine_NativeEngine_nativeGetEditorialPage<'a>(
    mut env: JNIEnv<'a>,
    _cls: JObject<'a>,
    book_id: jlong,
    page: jint,
) -> JString<'a> {
    let out = eng()
        .and_then(|e| e.get_editorial_page(book_id, page.max(0) as u32))
        .map(|v| v.to_string())
        .unwrap_or_else(err_json);
    to_jstring(&mut env, &out)
}

#[no_mangle]
pub extern "system" fn Java_br_leitor_engine_NativeEngine_nativeLookupWord<'a>(
    mut env: JNIEnv<'a>,
    _cls: JObject<'a>,
    book_id: jlong,
    page: jint,
    segment_id: jlong,
    word: JString<'a>,
    phrase: JString<'a>,
) -> JString<'a> {
    let w = jstr(&mut env, &word);
    let p = jstr(&mut env, &phrase);
    let p_opt = (!p.trim().is_empty()).then_some(p.as_str());
    let out = eng()
        .and_then(|e| e.lookup_word(book_id, page.max(0) as u32, segment_id, &w, p_opt))
        .map(|v| v.to_string())
        .unwrap_or_else(err_json);
    to_jstring(&mut env, &out)
}

#[no_mangle]
pub extern "system" fn Java_br_leitor_engine_NativeEngine_nativeTranslateUrgent<'a>(
    env: JNIEnv<'a>,
    _cls: JObject<'a>,
    segment_ids: JLongArray<'a>,
) {
    if let Ok(len) = env.get_array_length(&segment_ids) {
        let mut buf = vec![0i64; len.max(0) as usize];
        if env.get_long_array_region(&segment_ids, 0, &mut buf).is_ok() {
            if let Ok(e) = eng() {
                e.translate_urgent(&buf);
            }
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_br_leitor_engine_NativeEngine_nativeRequestOcr(
    _env: JNIEnv,
    _cls: JObject,
    book_id: jlong,
    page: jint,
) {
    if let Ok(e) = eng() {
        e.request_ocr(book_id, page.max(0) as u32);
    }
}

#[no_mangle]
pub extern "system" fn Java_br_leitor_engine_NativeEngine_nativeSaveVocab<'a>(
    mut env: JNIEnv<'a>,
    _cls: JObject<'a>,
    payload: JString<'a>,
) -> jlong {
    let s = jstr(&mut env, &payload);
    eng()
        .and_then(|e| e.save_vocab(&s))
        .unwrap_or_else(|e| {
            log::error!("saveVocab: {e:#}");
            -1
        })
}

#[no_mangle]
pub extern "system" fn Java_br_leitor_engine_NativeEngine_nativeDeleteVocab(
    _env: JNIEnv,
    _cls: JObject,
    id: jlong,
) {
    if let Err(e) = eng().and_then(|e| e.delete_vocab(id)) {
        log::error!("deleteVocab: {e:#}");
    }
}

#[no_mangle]
pub extern "system" fn Java_br_leitor_engine_NativeEngine_nativeListVocab<'a>(
    mut env: JNIEnv<'a>,
    _cls: JObject<'a>,
    mode: JString<'a>,
    query: JString<'a>,
) -> JString<'a> {
    let m = jstr(&mut env, &mode);
    let q = jstr(&mut env, &query);
    let out = eng()
        .and_then(|e| e.list_vocab(&m, &q))
        .map(|v| v.to_string())
        .unwrap_or_else(err_json);
    to_jstring(&mut env, &out)
}

#[no_mangle]
pub extern "system" fn Java_br_leitor_engine_NativeEngine_nativeReviewVocab<'a>(
    mut env: JNIEnv<'a>,
    _cls: JObject<'a>,
    id: jlong,
    rating: jint,
) -> JString<'a> {
    let out = eng()
        .and_then(|e| e.review_vocab(id, rating))
        .map(|v| v.to_string())
        .unwrap_or_else(err_json);
    to_jstring(&mut env, &out)
}
