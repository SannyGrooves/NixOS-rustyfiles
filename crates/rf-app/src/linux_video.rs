//! The video of the preview pane on Linux. On Windows the system's player draws in its own window over the pane; here the pane
//! draws the pictures itself, as `rf_win::preview_host::media_frame` gives them.

use std::sync::Arc;
use std::time::Duration;

use gpui::{AppContext as _, Context, IntoElement, ObjectFit, ParentElement, Render, RenderImage, Styled, StyledImage, Task, Window, div, img};

pub struct VideoBox {
    image: Option<Arc<RenderImage>>,
    /// The picture before this one: it may still be on its way to the screen, so it is let go one picture later.
    previous: Option<Arc<RenderImage>>,
    _task: Task<()>,
}

impl VideoBox {
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.on_release(|v: &mut Self, cx| {
            for image in [v.image.take(), v.previous.take()].into_iter().flatten() {
                cx.drop_image(image, None);
            }
        })
        .detach();
        // (ends with this view, which the pane drops when it stops the player)
        let task = cx.spawn(async move |this, cx| {
            let mut shown = f64::NAN;
            loop {
                let (frame, playing) = cx
                    .background_spawn(async move {
                        let playing = rf_win::preview_host::media_state().is_some_and(|s| s.playing);
                        (rf_win::preview_host::media_frame(shown), playing)
                    })
                    .await;
                if let Some(f) = frame {
                    shown = f.pts;
                    let Some(pixels) = image::RgbaImage::from_raw(f.width, f.height, f.bgra) else { break };
                    let image = Arc::new(RenderImage::new(vec![image::Frame::new(pixels)]));
                    let alive = this.update(cx, |v, cx| {
                        if let Some(old) = v.previous.take() {
                            cx.drop_image(old, None);
                        }
                        v.previous = v.image.replace(image);
                        cx.notify();
                    });
                    if alive.is_err() {
                        break;
                    }
                }
                // paused: only a seek changes the picture
                cx.background_executor().timer(Duration::from_millis(if playing { 8 } else { 150 })).await;
            }
        });
        Self { image: None, previous: None, _task: task }
    }
}

impl Render for VideoBox {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().absolute().inset_0().children(self.image.clone().map(|i| img(i).size_full().object_fit(ObjectFit::Contain)))
    }
}
