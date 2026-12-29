//! The Android app's entry points (`com.devianlabs.knightreview.offline.NativeReviews`).
//!
//! The app starts the service once, with the networks' place in its APK, then sends it the API
//! requests it would send the server. Every entry point catches panics: one must never unwind
//! into the Java VM.

#![allow(unsafe_code)]

use std::ffi::{CString, c_char, c_int};
use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use jni::JNIEnv;
use jni::objects::{JClass, JString};
use jni::sys::{jint, jlong, jstring};

use crate::networks;
use crate::service::{MobileConfig, Reply, Service};

static SERVICE: OnceLock<Service> = OnceLock::new();
static STARTING: Mutex<()> = Mutex::new(());

#[link(name = "log")]
unsafe extern "C" {
    fn __android_log_write(prio: c_int, tag: *const c_char, text: *const c_char) -> c_int;
}

/// One log event, written to logcat when the formatter is done with it.
#[derive(Default)]
struct Logcat(Vec<u8>);

impl Write for Logcat {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Drop for Logcat {
    fn drop(&mut self) {
        let text = String::from_utf8_lossy(&self.0);
        let Ok(text) = CString::new(text.trim_end().replace('\0', " ")) else {
            return;
        };
        const ANDROID_LOG_INFO: c_int = 4;
        // SAFETY: both strings are NUL-terminated and outlive the call.
        unsafe { __android_log_write(ANDROID_LOG_INFO, c"KnightReview".as_ptr(), text.as_ptr()) };
    }
}

fn init_logging() {
    let _ = tracing_subscriber::fmt()
        .with_writer(Logcat::default)
        .with_ansi(false)
        .without_time()
        .with_max_level(tracing::Level::INFO)
        .try_init();
}

fn string(env: &mut JNIEnv, value: &JString) -> Option<String> {
    if value.is_null() {
        return None;
    }
    env.get_string(value).ok().map(Into::into)
}

fn java_string(env: &mut JNIEnv, value: &str) -> jstring {
    env.new_string(value)
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

fn panic_message(panic: &(dyn std::any::Any + Send)) -> String {
    panic
        .downcast_ref::<&str>()
        .map(|s| (*s).to_owned())
        .or_else(|| panic.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "unknown panic".to_owned())
}

/// Maps one network out of the APK: `length` bytes at `offset` in the file `fd`.
fn network(fd: jint, offset: jlong, length: jlong) -> Result<&'static [u8], String> {
    let offset = u64::try_from(offset).map_err(|_| "negative offset".to_owned())?;
    let length = usize::try_from(length).map_err(|_| "bad length".to_owned())?;
    networks::map_fd(fd, offset, length).map_err(|e| format!("cannot map a network: {e}"))
}

#[allow(clippy::too_many_arguments)]
fn start(
    store_dir: String,
    engines: jint,
    big: (jint, jlong, jlong),
    small: (jint, jlong, jlong),
) -> Result<(), String> {
    let _starting = STARTING.lock().unwrap_or_else(|e| e.into_inner());
    if SERVICE.get().is_some() {
        return Ok(());
    }
    init_logging();
    let config = MobileConfig {
        store_dir: PathBuf::from(store_dir),
        engines: usize::try_from(engines).unwrap_or(1).max(1),
        big_network: network(big.0, big.1, big.2)?,
        small_network: network(small.0, small.1, small.2)?,
    };
    let service = Service::start(config)?;
    let _ = SERVICE.set(service);
    Ok(())
}

/// Starts the service; returns null, or why it could not start. Starting again does nothing.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn Java_com_devianlabs_knightreview_offline_NativeReviews_start<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    store_dir: JString<'local>,
    engines: jint,
    big_fd: jint,
    big_offset: jlong,
    big_length: jlong,
    small_fd: jint,
    small_offset: jlong,
    small_length: jlong,
) -> jstring {
    let Some(store_dir) = string(&mut env, &store_dir) else {
        return java_string(&mut env, "no store directory");
    };
    let outcome = catch_unwind(|| {
        start(
            store_dir,
            engines,
            (big_fd, big_offset, big_length),
            (small_fd, small_offset, small_length),
        )
    })
    .unwrap_or_else(|panic| Err(panic_message(panic.as_ref())));
    match outcome {
        Ok(()) => std::ptr::null_mut(),
        Err(e) => {
            tracing::error!("review service did not start: {e}");
            java_string(&mut env, &e)
        }
    }
}

/// One API request; returns the status, a line break, and the body.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_devianlabs_knightreview_offline_NativeReviews_request<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    method: JString<'local>,
    path: JString<'local>,
    body: JString<'local>,
) -> jstring {
    let method = string(&mut env, &method).unwrap_or_default();
    let path = string(&mut env, &path).unwrap_or_default();
    let body = string(&mut env, &body);
    let reply = match SERVICE.get() {
        None => Reply {
            status: 503,
            body: r#"{"error":{"code":"engine_unavailable","message":"The engine on this phone is not ready.","details":null}}"#.to_owned(),
        },
        Some(service) => catch_unwind(AssertUnwindSafe(|| service.request(&method, &path, body)))
            .unwrap_or_else(|panic| {
                let message = panic_message(panic.as_ref());
                tracing::error!("request {method} {path} panicked: {message}");
                Reply {
                    status: 500,
                    body: serde_json::json!({
                        "error": { "code": "internal_error", "message": message, "details": null }
                    })
                    .to_string(),
                }
            }),
    };
    java_string(&mut env, &format!("{}\n{}", reply.status, reply.body))
}

/// Stops the engines that are not searching; returns how many.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_devianlabs_knightreview_offline_NativeReviews_releaseIdle<
    'local,
>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> jint {
    let Some(service) = SERVICE.get() else {
        return 0;
    };
    catch_unwind(AssertUnwindSafe(|| service.release_idle()))
        .map(|n| jint::try_from(n).unwrap_or(jint::MAX))
        .unwrap_or(0)
}

/// What the service runs, as JSON (`service::Info`), or null before it starts.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_devianlabs_knightreview_offline_NativeReviews_info<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> jstring {
    let Some(service) = SERVICE.get() else {
        return std::ptr::null_mut();
    };
    let info = catch_unwind(AssertUnwindSafe(|| serde_json::to_string(&service.info())))
        .ok()
        .and_then(Result::ok)
        .unwrap_or_else(|| "{}".to_owned());
    java_string(&mut env, &info)
}
