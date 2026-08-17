//! 最小 JNI 字符串工具（无 `jni` crate 依赖，避免 crates.io 下载）。

use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_void};

pub type JNIEnv = *mut c_void;
pub type jclass = *mut c_void;
pub type jstring = *mut c_void;
pub type jboolean = u8;
pub type jint = i32;

type GetStringUtfFn = unsafe extern "C" fn(JNIEnv, jstring, *mut jboolean) -> *const c_char;
type ReleaseStringUtfFn = unsafe extern "C" fn(JNIEnv, jstring, *const c_char);
type NewStringUtfFn = unsafe extern "C" fn(JNIEnv, *const c_char) -> jstring;

// 自 NDK jni.h 解析的 JNINativeInterface 函数指针索引（含 4 个 reserved 槽位）。
const NEW_STRING_UTF: usize = 167;
const GET_STRING_UTF_CHARS: usize = 169;
const RELEASE_STRING_UTF_CHARS: usize = 170;

unsafe fn vtable_fn(env: JNIEnv, index: usize) -> *const c_void {
    debug_assert!(!env.is_null());
    let table = env as *const *const c_void;
    *table.add(index)
}

pub unsafe fn java_str(env: JNIEnv, input: jstring) -> Result<String, String> {
    if input.is_null() {
        return Ok(String::new());
    }
    let get: GetStringUtfFn = std::mem::transmute(vtable_fn(env, GET_STRING_UTF_CHARS));
    let release: ReleaseStringUtfFn = std::mem::transmute(vtable_fn(env, RELEASE_STRING_UTF_CHARS));
    let ptr = get(env, input, std::ptr::null_mut());
    if ptr.is_null() {
        return Err("GetStringUTFChars 返回 null".into());
    }
    let s = CStr::from_ptr(ptr).to_string_lossy().into_owned();
    release(env, input, ptr);
    Ok(s)
}

pub unsafe fn java_string(env: JNIEnv, s: &str) -> Result<jstring, String> {
    let c = CString::new(s).map_err(|e| e.to_string())?;
    let new_utf: NewStringUtfFn = std::mem::transmute(vtable_fn(env, NEW_STRING_UTF));
    let out = new_utf(env, c.as_ptr());
    if out.is_null() {
        return Err("NewStringUTF 返回 null".into());
    }
    Ok(out)
}

pub fn jstring_or_error(env: JNIEnv, result: Result<String, String>) -> jstring {
    match result {
        Ok(s) => match unsafe { java_string(env, &s) } {
            Ok(j) => j,
            Err(e) => match unsafe { java_string(env, &format!("ERROR:{e}")) } {
                Ok(j) => j,
                Err(_) => std::ptr::null_mut(),
            },
        },
        Err(e) => match unsafe { java_string(env, &format!("ERROR:{e}")) } {
            Ok(j) => j,
            Err(_) => std::ptr::null_mut(),
        },
    }
}
