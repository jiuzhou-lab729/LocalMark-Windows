// GPUI input technique adapted from examples/input.rs (Apache-2.0).
// Copyright 2022-2025 Zed Industries, Inc. See LICENSE-GPUI.
// LocalMark adds virtual multiline layout, document IME, history and live preview.
#![windows_subsystem = "windows"]
mod bench;
mod input;
mod keymap;
mod styles;
mod surface;
use gpui::{prelude::*, *};
use gpui_platform::application;
use localmark_core::{Edit, Editor, Kind, Rope, ViewModel, parse};
use std::{ops::Range, sync::Arc};
use surface::Row;

const SAMPLE: &str = r#"# LocalMark

点击任意段落，就能看到它的 **Markdown 源码**。离开后，排版会自动恢复。

## 试试键盘

- 用方向键在段落之间移动
- 输入中文，按 Ctrl+Z 撤销一次上屏
- 选中内容，按 Ctrl+C 复制原文

> 文字保留在本机。这个版本只在内存中编辑，关闭前请复制要保留的内容。

~~~rust
fn main() {
    println!("你好，LocalMark");
}
~~~

---

试着写下一行 *新的内容*，或者输入一段 `inline code`。
"#;
struct Job {
    revision: u64,
    rope: Rope,
    old: Arc<ViewModel>,
}
struct Sheet {
    focus: FocusHandle,
    doc: Editor,
    view: Arc<ViewModel>,
    rendered: Option<u64>,
    rendered_rope: Option<Rope>,
    queue: async_channel::Sender<Job>,
    top: usize,
    scroll_y: f32,
    reveal: bool,
    rows: Vec<Row>,
    dragging: bool,
    name: String,
    bench: bool,
}
impl Sheet {
    fn new(source: &str, name: String, bench: bool, cx: &mut Context<Self>) -> Self {
        let (queue, rx) = async_channel::bounded::<Job>(1);
        let (tx, results) = async_channel::bounded(1);
        std::thread::spawn(move || {
            while let Ok(job) = rx.recv_blocking() {
                let mut vm = parse(&job.rope.to_string());
                vm.reconcile(&job.old);
                if tx.send_blocking((job.revision, Arc::new(vm))).is_err() {
                    break;
                }
            }
        });
        cx.spawn(async move |weak, cx| {
            while let Ok((revision, vm)) = results.recv().await {
                if weak
                    .update(cx, |this, cx| {
                        let retired = if revision == this.doc.revision {
                            if !this.reveal
                                && let Some(old) = this.view.lines.get(this.top)
                            {
                                let rel = this.top.saturating_sub(old.block);
                                if vm.lines.get(this.top).map(|l| l.id) != Some(old.id)
                                    && let Some(pos) = vm.lines.iter().position(|l| l.id == old.id)
                                {
                                    this.top = pos + rel;
                                }
                            }
                            this.rendered = Some(revision);
                            let old_source = this.rendered_rope.replace(this.doc.rope.clone());
                            let last = std::mem::replace(&mut this.view, vm);
                            cx.notify();
                            (last, old_source)
                        } else {
                            (vm, None)
                        };
                        // Stale results can be as large as the current projection.
                        cx.background_executor()
                            .spawn(async move { drop(retired) })
                            .detach();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        let mut doc = Editor::new(source);
        if !bench && source == SAMPLE {
            let i = doc.line_start(2);
            doc.select(i..i, false);
        }
        let s = Self {
            focus: cx.focus_handle(),
            doc,
            view: Arc::new(ViewModel::default()),
            rendered: None,
            rendered_rope: None,
            queue,
            top: 0,
            scroll_y: 0.,
            reveal: true,
            rows: vec![],
            dragging: false,
            name,
            bench,
        };
        s.enqueue();
        s
    }
    fn enqueue(&self) {
        let _ = self.queue.force_send(Job {
            revision: self.doc.revision,
            rope: self.doc.rope.clone(),
            old: self.view.clone(),
        });
    }
    fn changed(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.enqueue();
        self.reveal = true;
        w.notify_text_input_changed(&self.focus);
        cx.notify();
    }
    fn move_caret(&mut self, to: usize, extend: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.doc.unmark();
        let anchor = if !extend {
            to
        } else if self.doc.reversed {
            self.doc.selection.end
        } else {
            self.doc.selection.start
        };
        self.doc.select(anchor.min(to)..anchor.max(to), to < anchor);
        self.reveal = true;
        w.notify_text_selection_changed(&self.focus);
        cx.notify();
    }
    fn replace(&mut self, range: Range<usize>, text: &str, w: &mut Window, cx: &mut Context<Self>) {
        self.doc.apply(Edit {
            range,
            replacement: text.into(),
        });
        self.changed(w, cx);
    }
    fn mouse(&mut self, p: Point<Pixels>, extend: bool, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(pos) = self.hit(p) {
            self.move_caret(pos, extend, w, cx)
        }
    }
}
impl Render for Sheet {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.bench && self.rendered.is_some() {
            self.bench = false;
            bench::start(cx.entity(), w);
        }
        let entity = cx.entity();
        let row = self.doc.row(self.doc.caret());
        let col = self.doc.to_utf16(self.doc.caret()) - self.doc.to_utf16(self.doc.line_start(row));
        let info = format!("第 {} 行    第 {} 列      ·      UTF-8", row + 1, col + 1);
        let current = match self.view.lines.get(row).map(|l| l.kind) {
            Some(Kind::Heading(_)) => "标题",
            Some(Kind::Code) => "代码",
            Some(Kind::Quote) => "引用",
            Some(Kind::List) => "列表",
            Some(Kind::Rule) => "分隔线",
            _ => "正文",
        };
        let edit = div()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .cursor(CursorStyle::IBeam)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, w, cx| {
                    w.focus(&this.focus, cx);
                    this.dragging = true;
                    this.mouse(e.position, e.modifiers.shift, w, cx);
                }),
            )
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, w, cx| {
                if this.dragging {
                    this.mouse(e.position, true, w, cx)
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.dragging = false),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.dragging = false),
            )
            .on_scroll(cx.listener(|this, e: &ScrollEvent, _, cx| {
                this.scroll_y -= f32::from(e.delta.pixel_delta(px(32.)).y);
                this.reveal = false;
                cx.notify();
            }))
            .child(
                canvas(
                    |_, _, _| (),
                    move |b, _, w, cx| entity.update(cx, |this, cx| this.draw(b, w, cx)),
                )
                .size_full(),
            );
        let outer = div()
            .size_full()
            .bg(white())
            .text_color(rgb(0x57606a))
            .font_family("Microsoft YaHei UI")
            .text_size(px(13.))
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            .key_context("Editor")
            .child(
                div()
                    .h(px(46.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_6()
                    .border_b_1()
                    .border_color(rgb(0xeaeef2))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .font_family("Segoe UI")
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(0x0969da))
                                    .child("LocalMark"),
                            )
                            .child(" / ")
                            .child(self.name.clone()),
                    )
                    .child("内存编辑 · 关闭前请复制内容"),
            )
            .child(edit)
            .child(
                div()
                    .h(px(32.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_between()
                    .bg(rgb(0xf6f8fa))
                    .px_6()
                    .child(format!("{}    ·    实时预览", current))
                    .child(info),
            );
        keymap::bind(outer, cx)
    }
}
fn main() {
    let arg = std::env::args_os().nth(1);
    let measure = arg.as_deref() == Some(std::ffi::OsStr::new("--bench-frame"));
    let (text, name) = if measure {
        (bench::sample(), "1 MiB".into())
    } else if let Some(path) = arg {
        let file = std::path::PathBuf::from(path);
        match std::fs::read_to_string(&file) {
            Ok(s) => (
                s,
                file.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
            ),
            Err(e) => (format!("打开失败，未写入文件。{e}"), "读取错误".into()),
        }
    } else {
        (SAMPLE.to_string(), "欢迎.md".into())
    };
    application().run(move |cx: &mut App| {
        keymap::install(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit()
            }
        })
        .detach();
        let bounds = Bounds::centered(None, size(px(960.), px(810.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            move |w, cx| {
                w.set_window_title("LocalMark · M1");
                let e = cx.new(|cx| Sheet::new(&text, name, measure, cx));
                let focus = e.read(cx).focus.clone();
                w.focus(&focus, cx);
                e
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
