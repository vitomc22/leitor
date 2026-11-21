//! Ponte JNI com a camada Java mínima (br.leitor.MainActivity).

use std::os::fd::FromRawFd;
use std::sync::OnceLock;

use anyhow::{anyhow, Result};
use jni::objects::{GlobalRef, JObject, JString, JValue};
use jni::sys::{jboolean, jint};
use jni::{JNIEnv, JavaVM};

use crate::events::{post, SysMsg};

static VM: OnceLock<JavaVM> = OnceLock::new();
static ACTIVITY: OnceLock<GlobalRef> = OnceLock::new();

pub fn init(vm_ptr: *mut std::ffi::c_void, activity_ptr: *mut std::ffi::c_void) {
    let vm = unsafe { JavaVM::from_raw(vm_ptr as *mut jni::sys::JavaVM) }.expect("JavaVM");
    {
        let env = vm.attach_current_thread().expect("attach");
        let obj = unsafe { JObject::from_raw(activity_ptr as jni::sys::jobject) };
        let g = env.new_global_ref(obj).expect("global ref");
        let _ = ACTIVITY.set(g);
    }
    let _ = VM.set(vm);
}

fn with_env<R>(f: impl FnOnce(&mut JNIEnv, &JObject) -> Result<R>) -> Result<R> {
    let vm = VM.get().ok_or_else(|| anyhow!("JNI não iniciado"))?;
    let act = ACTIVITY.get().ok_or_else(|| anyhow!("sem activity"))?;
    let mut env = vm.attach_current_thread().map_err(|e| anyhow!("attach: {e}"))?;
    let r = f(&mut env, act.as_obj());
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_describe();
        let _ = env.exception_clear();
        return Err(anyhow!("exceção Java"));
    }
    r
}

pub fn pick_book() {
    let r = with_env(|env, act| {
        env.call_method(act, "pickBook", "()V", &[])?;
        Ok(())
    });
    if let Err(e) = r {
        log::error!("pickBook: {e}");
    }
}

pub fn open_uri(uri: &str) -> Result<std::fs::File> {
    let fd = with_env(|env, act| {
        let s = env.new_string(uri)?;
        Ok(env
            .call_method(act, "openFd", "(Ljava/lang/String;)I", &[JValue::Object(&s)])?
            .i()?)
    })?;
    if fd < 0 {
        return Err(anyhow!(
            "não foi possível reabrir o arquivo (permissão perdida?). Adicione o livro de novo."
        ));
    }
    Ok(unsafe { std::fs::File::from_raw_fd(fd) })
}

/// state: 0 = parar, 1 = traduzindo, 2 = pausado.
pub fn service(title: &str, pct: i32, state: i32) {
    let r = with_env(|env, act| {
        let s = env.new_string(title)?;
        env.call_method(
            act,
            "service",
            "(Ljava/lang/String;II)V",
            &[JValue::Object(&s), JValue::Int(pct), JValue::Int(state)],
        )?;
        Ok(())
    });
    if let Err(e) = r {
        log::error!("service: {e}");
    }
}

pub fn move_task_to_back() {
    let _ = with_env(|env, act| {
        env.call_method(act, "toBack", "()V", &[])?;
        Ok(())
    });
}

pub fn external_dir() -> Option<String> {
    with_env(|env, act| {
        let o = env.call_method(act, "externalDir", "()Ljava/lang/String;", &[])?.l()?;
        if o.is_null() {
            return Ok(None);
        }
        let s: String = env.get_string(&JString::from(o))?.into();
        Ok(Some(s))
    })
    .ok()
    .flatten()
}

pub fn bench_arg() -> Option<String> {
    intent_extra("bench")
}

pub fn intent_extra(key: &str) -> Option<String> {
    with_env(|env, act| {
        let k = env.new_string(key)?;
        let o = env
            .call_method(act, "extra", "(Ljava/lang/String;)Ljava/lang/String;", &[JValue::Object(&k)])?
            .l()?;
        if o.is_null() {
            return Ok(None);
        }
        let s: String = env.get_string(&JString::from(o))?.into();
        Ok(Some(s))
    })
    .ok()
    .flatten()
}

#[no_mangle]
pub extern "system" fn Java_br_leitor_MainActivity_nativeOnBookPicked(
    mut env: JNIEnv,
    _this: JObject,
    fd: jint,
    uri: JString,
    name: JString,
) {
    let uri: String = env.get_string(&uri).map(Into::into).unwrap_or_default();
    let name: String = env.get_string(&name).map(Into::into).unwrap_or_default();
    post(SysMsg::BookPicked { fd, uri, name });
}

#[no_mangle]
pub extern "system" fn Java_br_leitor_MainActivity_nativeOnBattery(_env: JNIEnv, _this: JObject, level: jint, charging: jboolean) {
    post(SysMsg::Battery {
        level,
        charging: charging != 0,
    });
}
