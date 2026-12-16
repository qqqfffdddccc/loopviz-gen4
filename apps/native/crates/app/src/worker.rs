//! Поток сцены: моды (QuickJS) выполняются здесь, а не в потоке интерфейса. Интерфейс отправляет запрос кадра
//! (сцена, время, размер) и сразу возвращается; готовый кадр приходит сообщением через подписку iced.
//! Одновременно в работе не больше одного запроса, лишние схлопываются до последнего.

use std::collections::HashMap;
use std::sync::mpsc;
use std::sync::{Arc, Mutex, OnceLock};

use iced::futures::stream;
use iced::Subscription;
use loopviz_core::layout::Slot;
use loopviz_mods::fonts::Fonts;
use loopviz_render::frame::FrameDraw;
use loopviz_render::scene::{SceneBuilder, SceneSpec};

pub struct Request {
    pub spec: SceneSpec,
    pub t: f32,
    pub w: u32,
    pub h: u32,
}

pub struct Reply {
    pub frame: Arc<FrameDraw>,
    pub errors: HashMap<Slot, String>,
    pub build_ms: f64,
}

type ReplyRx = tokio::sync::mpsc::UnboundedReceiver<Arc<Reply>>;

static REPLIES: OnceLock<Mutex<Option<ReplyRx>>> = OnceLock::new();

pub struct SceneWorker {
    tx: mpsc::Sender<Request>,
}

impl SceneWorker {
    pub fn spawn(fonts: Arc<Fonts>) -> SceneWorker {
        let (tx, rx) = mpsc::channel::<Request>();
        let (rtx, rrx) = tokio::sync::mpsc::unbounded_channel();
        let _ = REPLIES.set(Mutex::new(Some(rrx)));
        std::thread::Builder::new()
            .name("scene".into())
            .spawn(move || {
                let mut scene = SceneBuilder::new(fonts).expect("хост модов");
                while let Ok(mut req) = rx.recv() {
                    // Если пока считали, пришли новые запросы, берём последний.
                    while let Ok(newer) = rx.try_recv() {
                        req = newer;
                    }
                    let start = std::time::Instant::now();
                    let frame = scene.build(&req.spec, req.t, req.w, req.h);
                    let reply = Reply { frame: Arc::new(frame), errors: scene.errors.clone(), build_ms: start.elapsed().as_secs_f64() * 1000.0 };
                    if rtx.send(Arc::new(reply)).is_err() {
                        break;
                    }
                }
            })
            .expect("поток сцены");
        SceneWorker { tx }
    }

    pub fn request(&self, req: Request) {
        let _ = self.tx.send(req);
    }
}

/// Подписка на готовые кадры. Приёмник один на процесс: подписка забирает его при первом запуске.
pub fn replies<M: 'static + Send>(f: fn(Arc<Reply>) -> M) -> Subscription<M> {
    Subscription::run_with(f, |f| {
        let f = *f;
        let rx = REPLIES.get().and_then(|m| m.lock().unwrap().take());
        stream::unfold(rx, move |rx| async move {
            let mut rx = rx?;
            let reply = rx.recv().await?;
            Some((f(reply), Some(rx)))
        })
    })
}
