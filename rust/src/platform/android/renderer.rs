//! Android OpenGL ES bridge for the shared egui 0.37 view.
//! Binary EGR2 packet and input mapping adapted from Blazer's MIT renderer.
//! Surface ownership belongs to the Activity, not the global speech session.
mod input;
mod packet;
mod textures;

use egui::{Context, Vec2};
use input::{InputEvent, InputQueue, InputState};
use iris_live_stt_application::{
    ClientSession, Intent, Notifier, RequestId, Snapshot, SubmitError,
};
use iris_live_stt_client_core::ClientHandle;
use iris_live_stt_client_ui::SpeechView;
use iris_live_stt_presentation::Controller;
use jni::objects::{Global, JByteArray, JClass, JString, JValue};
use jni::sys::{jboolean, jfloat, jint, jlong};
use jni::{Env, JavaVM, NativeMethod, jni_sig, jni_str, native_method};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicI64, Ordering},
    },
    time::Duration,
};
use textures::Textures;

const MAX_FRAME_SIDE: i32 = 4096;
static NEXT_SURFACE: AtomicI64 = AtomicI64::new(1);
static ACTIVE_SURFACE: Mutex<Option<Arc<Surface>>> = Mutex::new(None);

const _: NativeMethod = native_method! {
    java_type = "dev.tinyasr.app.IrisLiveSTTEguiNative",
    static extern fn create() -> jlong,
};
const _: NativeMethod = native_method! {
    java_type = "dev.tinyasr.app.IrisLiveSTTEguiNative",
    static extern fn destroy(handle: jlong),
};
const _: NativeMethod = native_method! {
    java_type = "dev.tinyasr.app.IrisLiveSTTEguiNative",
    name = "surfaceReset",
    static extern fn surface_reset(handle: jlong),
};
const _: NativeMethod = native_method! {
    java_type = "dev.tinyasr.app.IrisLiveSTTEguiNative",
    static extern fn render(handle: jlong, width: jint, height: jint, density: jfloat, now_nanos: jlong) -> [jbyte],
};
const _: NativeMethod = native_method! {
    java_type = "dev.tinyasr.app.IrisLiveSTTEguiNative",
    static extern fn touch(handle: jlong, action: jint, pointer_id: jint, x: jfloat, y: jfloat),
};
const _: NativeMethod = native_method! {
    java_type = "dev.tinyasr.app.IrisLiveSTTEguiNative",
    static extern fn key(handle: jlong, code: jint, down: jboolean, meta: jint),
};
const _: NativeMethod = native_method! {
    java_type = "dev.tinyasr.app.IrisLiveSTTEguiNative",
    static extern fn text(handle: jlong, value: JString),
};
const _: NativeMethod = native_method! {
    java_type = "dev.tinyasr.app.IrisLiveSTTEguiNative",
    static extern fn paste(handle: jlong, value: JString),
};
const _: NativeMethod = native_method! {
    java_type = "dev.tinyasr.app.IrisLiveSTTEguiNative",
    static extern fn ime(handle: jlong, phase: jint, value: JString),
};
const _: NativeMethod = native_method! {
    java_type = "dev.tinyasr.app.IrisLiveSTTEguiNative",
    name = "deleteSurrounding",
    static extern fn delete_surrounding(handle: jlong, before: jint, after: jint),
};

struct AttachedClient(Arc<ClientHandle>);

impl ClientSession for AttachedClient {
    fn snapshot(&self) -> Option<Snapshot> {
        self.0.snapshot()
    }
    fn send(&self, intent: Intent) -> Result<RequestId, SubmitError> {
        self.0.send(intent)
    }
    fn subscribe(&self, notifier: Notifier) -> Result<u64, SubmitError> {
        self.0.subscribe(notifier)
    }
    fn unsubscribe(&self, id: u64) {
        self.0.unsubscribe(id);
    }
    fn shutdown(&self) {
        // A graphical view cannot terminate the shared process-wide session.
    }
}

struct JavaUi {
    vm: JavaVM,
    class: Global<JClass<'static>>,
    handle: jlong,
}

impl JavaUi {
    fn repaint(&self, delay: Duration) {
        let millis = jlong::try_from(delay.as_millis()).unwrap_or(i64::MAX);
        let _ = self.vm.attach_current_thread(|env| {
            env.call_static_method(
                &*self.class,
                jni_str!("requestRender"),
                jni_sig!("(JJ)V"),
                &[JValue::Long(self.handle), JValue::Long(millis)],
            )?;
            Ok::<(), jni::errors::Error>(())
        });
    }
}

struct Surface {
    id: jlong,
    java: Arc<JavaUi>,
    client: Arc<ClientHandle>,
    input: Mutex<InputQueue>,
    renderer: Mutex<Option<Renderer>>,
}

impl Surface {
    fn renderer(&self) -> Result<Renderer, String> {
        let ctx = Context::default();
        let java = self.java.clone();
        ctx.set_request_repaint_callback(move |request| java.repaint(request.delay));
        let wake = self.java.clone();
        let repaint: Notifier = Arc::new(move || wake.repaint(Duration::ZERO));
        let controller = Controller::new(Box::new(AttachedClient(self.client.clone())), repaint)
            .map_err(|error| format!("Cannot attach egui renderer: {error:?}"))?;
        let view = SpeechView::new(&ctx, controller);
        Ok(Renderer {
            ctx,
            view,
            input: InputState::default(),
            textures: Textures::default(),
        })
    }

    fn draw(&self, frame: Frame) -> Option<Vec<u8>> {
        let mut guard = self.renderer.lock().ok()?;
        if guard.is_none() {
            *guard = self.renderer().ok();
        }
        let renderer = guard.as_mut()?;
        let mut incoming = std::mem::take(&mut *self.input.lock().ok()?);
        let packet = renderer.render(frame, &mut incoming);
        drop(guard);
        packet
    }
}

struct Renderer {
    ctx: Context,
    view: SpeechView,
    input: InputState,
    textures: Textures,
}

#[derive(Clone, Copy)]
struct Frame {
    size_pixels: Vec2,
    density: f32,
    now_seconds: f64,
}

impl Frame {
    fn new(width: jint, height: jint, density: jfloat, now_nanos: jlong) -> Option<Self> {
        if !(1..=MAX_FRAME_SIDE).contains(&width)
            || !(1..=MAX_FRAME_SIDE).contains(&height)
            || !density.is_finite()
            || !(0.5..=8.0).contains(&density)
            || now_nanos < 0
        {
            return None;
        }
        Some(Self {
            size_pixels: egui::vec2(
                f32::from(u16::try_from(width).ok()?),
                f32::from(u16::try_from(height).ok()?),
            ),
            density,
            now_seconds: f64::from(u32::try_from(now_nanos / 1_000_000_000).ok()?)
                + f64::from(u32::try_from(now_nanos % 1_000_000_000).ok()?) * 1.0e-9,
        })
    }
}

impl Renderer {
    fn render(&mut self, frame: Frame, events: &mut InputQueue) -> Option<Vec<u8>> {
        let scale = frame.density * self.ctx.zoom_factor();
        let input = self.input.take_raw(events, frame, scale);
        let mut output = self.ctx.run_ui(input, |ui| self.view.ui(ui));
        if self.textures.prepare(&mut output.textures_delta).is_none() {
            output.textures_delta.clear();
            self.textures.request_replay();
            return None;
        }
        packet::encode(&self.ctx, output, frame, self.input.take_paste_request())
    }
}

fn surface(id: jlong) -> Option<Arc<Surface>> {
    ACTIVE_SURFACE
        .lock()
        .ok()?
        .as_ref()
        .filter(|surface| surface.id == id)
        .cloned()
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "JNI static class handle must be passed by value"
)]
#[expect(
    clippy::needless_pass_by_ref_mut,
    reason = "JNI native_method ABI requires mutable Env"
)]
fn create(env: &mut Env<'_>, class: JClass<'_>) -> jni::errors::Result<jlong> {
    let Some(client) = super::bridge::attach_client() else {
        return Ok(0);
    };
    let Ok(mut slot) = ACTIVE_SURFACE.lock() else {
        return Ok(0);
    };
    if slot.is_some() {
        return Ok(0);
    }
    let id = NEXT_SURFACE.fetch_add(1, Ordering::Relaxed);
    let java = Arc::new(JavaUi {
        vm: env.get_java_vm()?,
        class: env.new_global_ref(&class)?,
        handle: id,
    });
    *slot = Some(Arc::new(Surface {
        id,
        java,
        client,
        input: Mutex::new(InputQueue::default()),
        renderer: Mutex::new(None),
    }));
    drop(slot);
    Ok(id)
}

fn destroy(env: &mut Env<'_>, _: JClass<'_>, id: jlong) -> jni::errors::Result<()> {
    let Ok(mut slot) = ACTIVE_SURFACE.lock() else {
        env.throw_new(
            jni_str!("java/lang/IllegalStateException"),
            jni_str!("Speech surface registry is poisoned"),
        )?;
        return Ok(());
    };
    if slot.as_ref().is_some_and(|surface| surface.id == id) {
        *slot = None;
    }
    drop(slot);
    Ok(())
}

fn surface_reset(env: &mut Env<'_>, _: JClass<'_>, id: jlong) -> jni::errors::Result<()> {
    if let Some(surface) = surface(id) {
        match surface.renderer.lock() {
            Ok(mut guard) => {
                if let Some(renderer) = guard.as_mut() {
                    renderer.textures.request_replay();
                }
            }
            Err(_) => {
                env.throw_new(
                    jni_str!("java/lang/IllegalStateException"),
                    jni_str!("Speech renderer is poisoned"),
                )?;
            }
        }
    }
    Ok(())
}

fn render<'local>(
    env: &mut Env<'local>,
    _: JClass<'local>,
    id: jlong,
    width: jint,
    height: jint,
    density: jfloat,
    now_nanos: jlong,
) -> jni::errors::Result<JByteArray<'local>> {
    let packet = Frame::new(width, height, density, now_nanos)
        .zip(surface(id))
        .and_then(|(frame, surface)| surface.draw(frame));
    packet.map_or_else(
        || Ok(JByteArray::null()),
        |bytes| env.byte_array_from_slice(&bytes),
    )
}

fn push(id: jlong, event: InputEvent) {
    if let Some(surface) = surface(id)
        && let Ok(mut input) = surface.input.lock()
    {
        input.push(event);
        surface.java.repaint(Duration::ZERO);
    }
}

fn touch(
    env: &mut Env<'_>,
    _: JClass<'_>,
    id: jlong,
    action: jint,
    pointer_id: jint,
    x: jfloat,
    y: jfloat,
) -> jni::errors::Result<()> {
    let Some(event) = input::touch(action, pointer_id, x, y) else {
        env.throw_new(
            jni_str!("java/lang/IllegalArgumentException"),
            jni_str!("Invalid touch pointer event"),
        )?;
        return Ok(());
    };
    push(id, event);
    Ok(())
}

fn key(
    env: &mut Env<'_>,
    _: JClass<'_>,
    id: jlong,
    code: jint,
    down: jboolean,
    meta: jint,
) -> jni::errors::Result<()> {
    if !(0..=1024).contains(&code) || meta < 0 {
        env.throw_new(
            jni_str!("java/lang/IllegalArgumentException"),
            jni_str!("Invalid Android key event"),
        )?;
    } else {
        push(id, InputEvent::Key { code, down, meta });
    }
    Ok(())
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "JNI ABI owns Java String handles"
)]
#[expect(
    clippy::needless_pass_by_ref_mut,
    reason = "JNI wrapper provides mutable Env"
)]
fn text(
    env: &mut Env<'_>,
    _: JClass<'_>,
    id: jlong,
    value: JString<'_>,
) -> jni::errors::Result<()> {
    push_text(env, id, &value, egui::Event::Text)
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "JNI ABI owns Java String handles"
)]
#[expect(
    clippy::needless_pass_by_ref_mut,
    reason = "JNI wrapper provides mutable Env"
)]
fn paste(
    env: &mut Env<'_>,
    _: JClass<'_>,
    id: jlong,
    value: JString<'_>,
) -> jni::errors::Result<()> {
    push_text(env, id, &value, egui::Event::Paste)
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "JNI ABI owns Java String handles"
)]
#[expect(
    clippy::needless_pass_by_ref_mut,
    reason = "JNI wrapper provides mutable Env"
)]
fn ime(
    env: &mut Env<'_>,
    _: JClass<'_>,
    id: jlong,
    phase: jint,
    value: JString<'_>,
) -> jni::errors::Result<()> {
    match phase {
        1 => push_text(env, id, &value, |text| {
            egui::Event::Ime(egui::ImeEvent::Preedit {
                text,
                active_range_chars: None,
            })
        }),
        2 => push_text(env, id, &value, |text| {
            egui::Event::Ime(egui::ImeEvent::Commit(text))
        }),
        3 => {
            push(
                id,
                InputEvent::Egui(egui::Event::Ime(egui::ImeEvent::Preedit {
                    text: String::new(),
                    active_range_chars: None,
                })),
            );
            Ok(())
        }
        _ => Ok(()),
    }
}

fn push_text(
    env: &Env<'_>,
    id: jlong,
    value: &JString<'_>,
    map: impl FnOnce(String) -> egui::Event,
) -> jni::errors::Result<()> {
    let text = value.mutf8_chars(env)?.to_string();
    if text.len() <= input::MAX_INPUT_BYTES {
        push(id, InputEvent::Egui(map(text)));
    }
    Ok(())
}

fn delete_surrounding(
    env: &mut Env<'_>,
    _: JClass<'_>,
    id: jlong,
    before: jint,
    after: jint,
) -> jni::errors::Result<()> {
    if !(0..=4096).contains(&before) || !(0..=4096).contains(&after) {
        env.throw_new(
            jni_str!("java/lang/IllegalArgumentException"),
            jni_str!("Invalid surrounding text deletion"),
        )?;
        return Ok(());
    }
    let (Ok(before_chars), Ok(after_chars)) = (usize::try_from(before), usize::try_from(after))
    else {
        return Ok(());
    };
    push(
        id,
        InputEvent::Egui(egui::Event::Ime(egui::ImeEvent::DeleteSurrounding {
            before_chars,
            after_chars,
        })),
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Frame, MAX_FRAME_SIDE};

    struct Fixture(iris_live_stt_application::Snapshot);

    impl iris_live_stt_application::ClientSession for Fixture {
        fn snapshot(&self) -> Option<iris_live_stt_application::Snapshot> {
            Some(self.0.clone())
        }
        fn send(
            &self,
            _: iris_live_stt_application::Intent,
        ) -> Result<iris_live_stt_application::RequestId, iris_live_stt_application::SubmitError>
        {
            Ok(iris_live_stt_application::RequestId(1))
        }
        fn subscribe(
            &self,
            _: iris_live_stt_application::Notifier,
        ) -> Result<u64, iris_live_stt_application::SubmitError> {
            Ok(1)
        }
        fn unsubscribe(&self, _: u64) {}
        fn shutdown(&self) {}
    }

    fn test_renderer() -> Result<super::Renderer, String> {
        use std::sync::Arc;
        let ctx = egui::Context::default();
        let snapshot = iris_live_stt_application::Snapshot {
            revision: 1,
            phase: iris_live_stt_domain::Phase::Idle,
            selected_model: None,
            models: Vec::new(),
            transcript: iris_live_stt_domain::transcript::Transcript::default(),
            settings: iris_live_stt_domain::settings::Settings::default(),
            last_error: None,
        };
        let controller = iris_live_stt_presentation::Controller::new(
            Box::new(Fixture(snapshot)),
            Arc::new(|| {}),
        )
        .map_err(|error| format!("Controller setup: {error:?}"))?;
        Ok(super::Renderer {
            view: iris_live_stt_client_ui::SpeechView::new(&ctx, controller),
            ctx,
            input: super::InputState::default(),
            textures: super::Textures::default(),
        })
    }

    #[test]
    fn shared_egui_renders_gles_frame_packets_and_replays_atlas() -> Result<(), String> {
        let mut renderer = test_renderer()?;
        let frame =
            super::Frame::new(1080, 1920, 3.0, 1_000_000_000).ok_or("Valid frame was rejected")?;
        let mut input = super::InputQueue::default();
        let packet = renderer
            .render(frame, &mut input)
            .ok_or("Initial egui packet was not created")?;
        assert_eq!(&packet[..4], b"EGR2");
        assert!(packet.len() < 32 * 1024 * 1024);
        assert!(u32::from_le_bytes(packet[4..8].try_into().map_err(|e| format!("{e}"))?) > 0);
        renderer.textures.request_replay();
        let replay = renderer
            .render(frame, &mut input)
            .ok_or("Texture replay failed")?;
        assert_eq!(&replay[..4], b"EGR2");
        assert!(u32::from_le_bytes(replay[4..8].try_into().map_err(|e| format!("{e}"))?) > 0);
        Ok(())
    }

    #[test]
    fn synthetic_touch_is_accepted_by_shared_egui_renderer() -> Result<(), String> {
        let mut renderer = test_renderer()?;
        let frame = super::Frame::new(390, 844, 1.0, 500_000_000)
            .ok_or("Valid mobile frame was rejected")?;
        let mut input = super::InputQueue::default();
        for action in [0, 1] {
            let event =
                super::input::touch(action, 0, 200.0, 780.0).ok_or("Valid touch was rejected")?;
            input.push(event);
        }
        let packet = renderer
            .render(frame, &mut input)
            .ok_or("Touch caused invalid egui frame")?;
        assert_eq!(&packet[..4], b"EGR2");
        Ok(())
    }

    #[test]
    fn frame_rejects_bad_dimensions_and_nonfinite_density() {
        assert!(Frame::new(0, 100, 1.0, 0).is_none());
        assert!(Frame::new(MAX_FRAME_SIDE + 1, 100, 1.0, 0).is_none());
        assert!(Frame::new(500, 300, f32::NAN, 0).is_none());
        assert!(Frame::new(500, 300, 3.0, 100).is_some());
    }
}
