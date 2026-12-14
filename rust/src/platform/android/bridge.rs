//! JNI transport, matching Blazer's safe `jni::native_method!` bindings.
//! All recording/IME permissions and screen lifecycle remain with Android OS.
use crate::core::{AndroidCore, android_intent};
use iris_live_stt_application::{Intent, Notifier};
use iris_live_stt_client_core::{AudioIngressSender, ClientHandle};
use jni::objects::{Global, JByteArray, JClass, JFloatArray, JString};
use jni::sys::{JNI_FALSE, JNI_TRUE, jboolean, jint, jlong};
use jni::{Env, JavaVM, NativeMethod, jni_sig, jni_str, native_method};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

static SESSION: Mutex<Option<AndroidSession>> = Mutex::new(None);

struct AndroidSession {
    core: AndroidCore,
    subscriber: u64,
}

// Native method exports use the same JNI version as Blazer, without unsafe
// raw pointers or manual JNI_OnLoad in first-party Rust code.
const _: NativeMethod = native_method! {
    java_type = "dev.tinyasr.app.RustSpeechBridge",
    static extern fn open(data_dir: JString) -> jboolean,
};
const _: NativeMethod = native_method! {
    java_type = "dev.tinyasr.app.RustSpeechBridge",
    static extern fn snapshot() -> JString,
};
const _: NativeMethod = native_method! {
    java_type = "dev.tinyasr.app.RustSpeechBridge",
    static extern fn command(code: jint, argument: JString) -> jlong,
};
const _: NativeMethod = native_method! {
    java_type = "dev.tinyasr.app.RustSpeechBridge",
    name = "pushAudio",
    static extern fn push_audio(samples: [jfloat], generation: jlong) -> jboolean,
};
const _: NativeMethod = native_method! {
    java_type = "dev.tinyasr.app.RustSpeechBridge",
    name = "pushAudio16",
    static extern fn push_audio16(pcm: [jbyte], bytes: jint, generation: jlong) -> jboolean,
};
const _: NativeMethod = native_method! {
    java_type = "dev.tinyasr.app.RustSpeechBridge",
    static extern fn close(),
};

#[expect(
    clippy::needless_pass_by_value,
    reason = "JNI static method ABI requires owned JClass and JString handles"
)]
fn open<'local>(
    env: &mut Env<'local>,
    owner: JClass<'local>,
    directory: JString<'local>,
) -> jni::errors::Result<jboolean> {
    let Ok(mut slot) = SESSION.lock() else {
        return Ok(JNI_FALSE);
    };
    if slot.is_some() {
        return Ok(JNI_TRUE);
    }
    let root = PathBuf::from(directory.mutf8_chars(env)?.to_string());
    let core = match AndroidCore::open(&root) {
        Ok(core) => core,
        Err(problem) => {
            env.throw_new(
                jni_str!("java/lang/IllegalStateException"),
                jni::strings::JNIString::from(problem),
            )?;
            return Ok(JNI_FALSE);
        }
    };
    let vm = env.get_java_vm()?;
    let reference = env.new_global_ref(&owner)?;
    let notifier: Notifier = Arc::new(move || notify_java(&vm, &reference));
    let Ok(subscriber) = core.client().subscribe(notifier) else {
        return Ok(JNI_FALSE);
    };
    *slot = Some(AndroidSession { core, subscriber });
    Ok(JNI_TRUE)
}

fn notify_java(vm: &JavaVM, owner: &Global<JClass<'static>>) {
    let _ = vm.attach_current_thread(|env| {
        env.call_static_method(&**owner, jni_str!("onNativeUpdate"), jni_sig!("()V"), &[])?;
        Ok::<(), jni::errors::Error>(())
    });
}

pub fn attach_client() -> Option<Arc<ClientHandle>> {
    current()
}

fn current() -> Option<Arc<ClientHandle>> {
    SESSION
        .lock()
        .ok()?
        .as_ref()
        .map(|session| session.core.client())
}

fn current_audio() -> Option<AudioIngressSender> {
    SESSION.lock().ok()?.as_ref()?.core.audio_sender()
}

fn snapshot<'local>(
    env: &mut Env<'local>,
    _: JClass<'local>,
) -> jni::errors::Result<JString<'local>> {
    let json = SESSION
        .lock()
        .ok()
        .and_then(|slot| slot.as_ref().and_then(|session| session.core.snapshot()))
        .map_or_else(|| "{}".to_owned(), |snapshot| snapshot.data.to_string());
    env.new_string(json)
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "JNI static method ABI requires owned JString handles"
)]
#[expect(
    clippy::needless_pass_by_ref_mut,
    reason = "JNI wrapper always receives mutable Env by ABI"
)]
fn command(
    env: &mut Env<'_>,
    _: JClass<'_>,
    code: jint,
    argument: JString<'_>,
) -> jni::errors::Result<jlong> {
    let text = argument.mutf8_chars(env)?.to_string();
    let Some(intent) = android_intent(code, &text) else {
        return Ok(0);
    };
    let result = match intent {
        // Pause and normal Stop are ordered after all PCM already accepted by the
        // JNI ingress. Stop is represented as Finalize, never the urgent preemptive Stop.
        Intent::Pause(owner) => current_audio()
            .filter(|audio| audio.pause(owner).is_ok())
            .map(|_| 1),
        Intent::Finalize(owner) | Intent::Stop(owner) | Intent::Backgrounded(owner) => {
            current_audio()
                .filter(|audio| audio.finalize(owner).is_ok())
                .map(|_| 1)
        }
        other => current().and_then(|client| {
            client
                .send(other)
                .ok()
                .and_then(|request| jlong::try_from(request.0).ok())
        }),
    };
    Ok(result.unwrap_or(0))
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "JNI static method ABI requires owned array handles"
)]
#[expect(
    clippy::needless_pass_by_ref_mut,
    reason = "JNI wrapper always receives mutable Env by ABI"
)]
fn push_audio<'local>(
    env: &mut Env<'local>,
    _: JClass<'local>,
    samples: JFloatArray<'local>,
    generation: jlong,
) -> jni::errors::Result<jboolean> {
    let length = samples.len(env)?;
    let Ok(generation) = u64::try_from(generation) else {
        return Ok(JNI_FALSE);
    };
    if !(1..=64_000).contains(&length) {
        return Ok(JNI_FALSE);
    }
    let mut pcm = vec![0.0; length];
    samples.get_region(env, 0, &mut pcm)?;
    let accepted = current_audio().is_some_and(|audio| audio.send(generation, pcm).is_ok());
    Ok(if accepted { JNI_TRUE } else { JNI_FALSE })
}

/// Android delivers PCM16LE bytes. Convert in Rust to avoid Java float[]
/// allocations in the `AudioRecord` callback; no decoder executes on that thread.
#[expect(
    clippy::needless_pass_by_value,
    reason = "JNI ABI owns Java array handles"
)]
#[expect(
    clippy::needless_pass_by_ref_mut,
    reason = "JNI wrapper requires mutable Env"
)]
fn push_audio16<'local>(
    env: &mut Env<'local>,
    _: JClass<'local>,
    samples: JByteArray<'local>,
    bytes: jint,
    generation: jlong,
) -> jni::errors::Result<jboolean> {
    let (Ok(length), Ok(generation)) = (usize::try_from(bytes), u64::try_from(generation)) else {
        return Ok(JNI_FALSE);
    };
    if !(2..=128_000).contains(&length) || length % 2 != 0 || length > samples.len(env)? {
        return Ok(JNI_FALSE);
    }
    let mut buffer = vec![0i8; length];
    samples.get_region(env, 0, &mut buffer)?;
    let pcm = pcm16_to_f32(&buffer);
    let accepted = current_audio().is_some_and(|audio| audio.send(generation, pcm).is_ok());
    Ok(if accepted { JNI_TRUE } else { JNI_FALSE })
}

fn pcm16_to_f32(bytes: &[i8]) -> Vec<f32> {
    bytes
        .chunks_exact(2)
        .map(|pair| {
            let raw = i16::from_le_bytes([pair[0].to_le_bytes()[0], pair[1].to_le_bytes()[0]]);
            f32::from(raw) * (1.0 / 32768.0)
        })
        .collect()
}

fn close(env: &mut Env<'_>, _: JClass<'_>) -> jni::errors::Result<()> {
    let session = if let Ok(mut guard) = SESSION.lock() {
        guard.take()
    } else {
        env.throw_new(
            jni_str!("java/lang/IllegalStateException"),
            jni_str!("Speech session lock poisoned"),
        )?;
        return Ok(());
    };
    if let Some(session) = session {
        session.core.client().unsubscribe(session.subscriber);
        session.core.shutdown();
    }
    Ok(())
}

#[cfg(test)]
mod pcm_tests {
    use super::pcm16_to_f32;

    #[test]
    fn pcm16_conversion_is_exact_and_signed() {
        let bytes = [0i8, -128, -1, 127, 0, 0, 0, 64];
        let out = pcm16_to_f32(&bytes);
        assert_eq!(out.len(), 4);
        assert!((out[0] + 1.0).abs() < 1e-6);
        assert!((out[1] - 32767.0 / 32768.0).abs() < 1e-6);
        assert!(out[2].abs() < 1e-6);
        assert!((out[3] - 0.5).abs() < 1e-6);
    }
}
