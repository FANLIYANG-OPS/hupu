//! Android JNI 桥接：暴露配置校验、任务启停与事件轮询给 Kotlin 层。

mod jni_shim;
mod runtime;

use std::sync::Mutex;

use hupu_core::crawler::client::{cookie_summary, validate_hupu_cookie};
use hupu_core::persistence::{load_config, save_config, AppPersistConfig};
use jni_shim::{jclass, jint, jstring, jstring_or_error, JNIEnv};

static RUNTIME: Mutex<Option<runtime::FfiRuntime>> = Mutex::new(None);

fn runtime_mut() -> Result<std::sync::MutexGuard<'static, Option<runtime::FfiRuntime>>, String> {
    RUNTIME
        .lock()
        .map_err(|_| "FFI runtime lock poisoned".to_string())
}

/// 校验 Cookie；成功返回摘要，失败返回 `ERROR:...`。
#[no_mangle]
pub unsafe extern "C" fn Java_com_hupu_crawler_HupuNative_validateCookie(
    env: JNIEnv,
    _class: jclass,
    cookie: jstring,
) -> jstring {
    let result = (|| {
        let cookie = jni_shim::java_str(env, cookie)?;
        validate_hupu_cookie(&cookie).map_err(|e| e.to_string())?;
        Ok(cookie_summary(&cookie))
    })();
    jstring_or_error(env, result)
}

/// 从 Cookie 解析登录 PUID。
#[no_mangle]
pub unsafe extern "C" fn Java_com_hupu_crawler_HupuNative_parseLoginPuid(
    env: JNIEnv,
    _class: jclass,
    cookie: jstring,
) -> jstring {
    let result = (|| {
        let cookie = jni_shim::java_str(env, cookie)?;
        hupu_core::crawler::private_message::parse_login_puid(&cookie)
            .ok_or_else(|| "Cookie 中未找到 puid".to_string())
    })();
    jstring_or_error(env, result)
}

/// 加载配置文件，返回 JSON 字符串。
#[no_mangle]
pub unsafe extern "C" fn Java_com_hupu_crawler_HupuNative_loadConfigJson(
    env: JNIEnv,
    _class: jclass,
    path: jstring,
) -> jstring {
    let result = (|| {
        let path = jni_shim::java_str(env, path)?;
        let config = load_config(std::path::Path::new(&path)).map_err(|e| e.to_string())?;
        serde_json::to_string(&config).map_err(|e| e.to_string())
    })();
    jstring_or_error(env, result)
}

/// 保存配置 JSON 到文件。
#[no_mangle]
pub unsafe extern "C" fn Java_com_hupu_crawler_HupuNative_saveConfigJson(
    env: JNIEnv,
    _class: jclass,
    path: jstring,
    json: jstring,
) -> jstring {
    let result = (|| {
        let path = jni_shim::java_str(env, path)?;
        let json = jni_shim::java_str(env, json)?;
        let config: AppPersistConfig =
            serde_json::from_str(&json).map_err(|e| format!("JSON 解析失败: {e}"))?;
        save_config(std::path::Path::new(&path), &config).map_err(|e| e.to_string())?;
        Ok(String::new())
    })();
    jstring_or_error(env, result)
}

/// 启动私信监听任务；config 为 `PmAutoReplyConfig` JSON。
#[no_mangle]
pub unsafe extern "C" fn Java_com_hupu_crawler_HupuNative_startPmAutoReply(
    env: JNIEnv,
    _class: jclass,
    config_json: jstring,
) -> jstring {
    let result = (|| {
        let json = jni_shim::java_str(env, config_json)?;
        let mut rt = runtime_mut()?;
        let runtime = rt.get_or_insert_with(runtime::FfiRuntime::new);
        runtime.start_pm_auto_reply(&json)
    })();
    jstring_or_error(env, result)
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_hupu_crawler_HupuNative_stopPmAutoReply(
    _env: JNIEnv,
    _class: jclass,
) {
    if let Ok(mut rt) = RUNTIME.lock() {
        if let Some(runtime) = rt.as_mut() {
            runtime.stop_pm_auto_reply();
        }
    }
}

/// 启动消息自动回复；config 为 `InboxAutoReplyConfig` JSON。
#[no_mangle]
pub unsafe extern "C" fn Java_com_hupu_crawler_HupuNative_startInboxAutoReply(
    env: JNIEnv,
    _class: jclass,
    config_json: jstring,
) -> jstring {
    let result = (|| {
        let json = jni_shim::java_str(env, config_json)?;
        let mut rt = runtime_mut()?;
        let runtime = rt.get_or_insert_with(runtime::FfiRuntime::new);
        runtime.start_inbox_auto_reply(&json)
    })();
    jstring_or_error(env, result)
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_hupu_crawler_HupuNative_stopInboxAutoReply(
    _env: JNIEnv,
    _class: jclass,
) {
    if let Ok(mut rt) = RUNTIME.lock() {
        if let Some(runtime) = rt.as_mut() {
            runtime.stop_inbox_auto_reply();
        }
    }
}

/// 启动楼中楼定时回复；config 为 `AutoReplyConfig` JSON。
#[no_mangle]
pub unsafe extern "C" fn Java_com_hupu_crawler_HupuNative_startAutoReply(
    env: JNIEnv,
    _class: jclass,
    config_json: jstring,
) -> jstring {
    let result = (|| {
        let json = jni_shim::java_str(env, config_json)?;
        let mut rt = runtime_mut()?;
        let runtime = rt.get_or_insert_with(runtime::FfiRuntime::new);
        runtime.start_auto_reply(&json)
    })();
    jstring_or_error(env, result)
}

#[no_mangle]
pub unsafe extern "C" fn Java_com_hupu_crawler_HupuNative_stopAutoReply(
    _env: JNIEnv,
    _class: jclass,
) {
    if let Ok(mut rt) = RUNTIME.lock() {
        if let Some(runtime) = rt.as_mut() {
            runtime.stop_auto_reply();
        }
    }
}

/// 轮询后台事件，返回 JSON 数组字符串。
#[no_mangle]
pub unsafe extern "C" fn Java_com_hupu_crawler_HupuNative_pollEvents(
    env: JNIEnv,
    _class: jclass,
) -> jstring {
    let result = (|| {
        let mut rt = runtime_mut()?;
        let runtime = rt.get_or_insert_with(runtime::FfiRuntime::new);
        runtime.poll_events_json()
    })();
    jstring_or_error(env, result)
}

/// 返回各任务运行状态 JSON。
#[no_mangle]
pub unsafe extern "C" fn Java_com_hupu_crawler_HupuNative_taskStatusJson(
    env: JNIEnv,
    _class: jclass,
) -> jstring {
    let result = (|| {
        let mut rt = runtime_mut()?;
        let runtime = rt.get_or_insert_with(runtime::FfiRuntime::new);
        runtime.task_status_json()
    })();
    jstring_or_error(env, result)
}

/// 库版本号。
#[no_mangle]
pub unsafe extern "C" fn Java_com_hupu_crawler_HupuNative_coreVersion(
    env: JNIEnv,
    _class: jclass,
) -> jstring {
    jstring_or_error(env, Ok("0.1.0".into()))
}

/// 停止全部后台任务。
#[no_mangle]
pub unsafe extern "C" fn Java_com_hupu_crawler_HupuNative_stopAll(
    _env: JNIEnv,
    _class: jclass,
) {
    if let Ok(mut rt) = RUNTIME.lock() {
        if let Some(runtime) = rt.as_mut() {
            runtime.stop_all();
        }
    }
}

/// JNI 测试：两数相加。
#[no_mangle]
pub unsafe extern "C" fn Java_com_hupu_crawler_HupuNative_add(
    _env: JNIEnv,
    _class: jclass,
    a: jint,
    b: jint,
) -> jint {
    a + b
}