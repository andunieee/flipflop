//! One open group (or paired peer's page): its header, tabs, and the tab showing.

use std::{
    cell::RefCell,
    collections::HashMap,
    io::Read,
    path::{Path, PathBuf},
    rc::Rc,
};

use flipflop::{
    core::{FileView, GroupInfo, GroupView, Peer, TabView, TextView},
    format,
};
use freya::{
    elements::image::ImageHandle,
    engine::prelude::{
        AlphaType, ColorType, FilterMode, ImageInfo, MipmapMode, Paint, SamplingOptions, SkData,
        SkImage, SkRect, raster_n32_premul,
    },
    prelude::*,
    radio::use_radio,
};
use iroh::EndpointId;

use crate::{
    backend::TYPING_PAUSE,
    hyper::{HyperView, Session},
    icons::Icon,
    model::{Channel, Model, Tone, group_title, peer_subtitle, peer_title},
    music::MusicTab,
    nav::{Edit, EditKind, Nav},
    pad::PadEditor,
    pages::{copy, rename_peer},
    theme::{Dim, look},
    widgets::*,
};

/// Files no longer offered that the files tab shows before "Show more".
const PAST_FILES: usize = 10;

#[derive(PartialEq)]
pub struct GroupPage {
    pub id: String,
}

impl Component for GroupPage {
    fn render(&self) -> impl IntoElement {
        let (c, d) = look();
        let nav = use_consume::<Nav>();
        let groups = use_radio::<Model, Channel>(Channel::Groups);
        let m = groups.read();
        let Some(info) = m.group(&self.id) else {
            return rect().into_element();
        };
        let view = m.views.get(&self.id).cloned().unwrap_or_default();
        let shown: Vec<&TabView> = view.tabs.iter().filter(|t| t.on).collect();
        let first = shown.first().map_or("info".to_owned(), |t| t.id.clone());
        let asked = nav.ui.read().group_tab.clone();
        // The tab asked for may be hidden (by anyone in the group): show the first one there is.
        let tab = if asked == "info" || shown.iter().any(|t| t.id == asked) {
            asked.clone()
        } else {
            first.clone()
        };
        let p = d.page_padding();

        let content = match tab.as_str() {
            "files" => FilesTab {
                gid: self.id.clone(),
                files: view.files.clone(),
            }
            .into_element(),
            "texts" => TextsTab {
                gid: self.id.clone(),
                texts: view.texts.clone(),
            }
            .into_element(),
            "pad" => PadEditor {
                gid: self.id.clone(),
                text: view.scratch.clone(),
                local: view.scratch_local,
            }
            .into_element(),
            "music" => MusicTab {
                gid: self.id.clone(),
                music: view.music.clone(),
            }
            .into_element(),
            "info" => InfoTab {
                gid: self.id.clone(),
            }
            .into_element(),
            app => shown
                .iter()
                .find(|t| t.id == app)
                .map(|t| match &t.app {
                    Some(a) if a.ready => rect()
                        .key(&format!("{}:{}:{}", self.id, t.id, a.hash))
                        .child(
                            AppTab {
                                gid: self.id.clone(),
                                tab: (*t).clone(),
                            }
                            .into_element(),
                        )
                        .into_element(),
                    _ => app_tab(t).into_element(),
                })
                .unwrap_or_else(|| rect().into_element()),
        };

        rect()
            .expanded()
            .padding((p, p, Dim::SPACE3, p))
            .spacing(Dim::SPACE3)
            .content(Content::flex())
            .child(
                rect()
                    .horizontal()
                    .width(Size::fill())
                    .content(Content::flex())
                    .spacing(Dim::SPACE2)
                    .cross_align(Alignment::Center)
                    .maybe(d.phone, |el| {
                        el.child(
                            IconButton::new(Icon::ArrowLeft, move |_| nav.close_group())
                                .tint(c.text_strong),
                        )
                    })
                    .child(
                        rect()
                            .width(Size::flex(1.))
                            .spacing(2.)
                            .child(txt(group_title(info), d.font_xl(), c.text_strong, 700).elide())
                            .maybe(info.name.is_some(), |el| {
                                el.child(
                                    txt(info.haiku.clone(), d.font_sm(), c.text_muted, 400).elide(),
                                )
                            }),
                    )
                    .child(
                        IconButton::new(Icon::Settings, move |_| {
                            nav.set_tab(if asked == "info" { &first } else { "info" })
                        })
                        .tint(if tab == "info" {
                            c.accent_text
                        } else {
                            c.text_muted
                        }),
                    ),
            )
            .maybe(info.waiting(), |el| {
                el.child(hint(format!(
                    "Waiting for {} to pair with you. What you send is queued here until then.",
                    group_title(info)
                )))
            })
            .maybe(!shown.is_empty(), |el| {
                el.child(TabStrip::new(
                    shown
                        .iter()
                        .map(|t| (t.id.clone(), t.title.clone()))
                        .collect(),
                    tab.clone(),
                    move |t: String| nav.set_tab(&t),
                ))
            })
            .child(
                rect()
                    .width(Size::fill())
                    .height(Size::flex(1.))
                    .child(content),
            )
            .into_element()
    }
}

// ---- files -----------------------------------------------------------------------------------

#[derive(PartialEq)]
struct FilesTab {
    gid: String,
    files: Vec<FileView>,
}

impl Component for FilesTab {
    fn render(&self) -> impl IntoElement {
        let (_, d) = look();
        let nav = use_consume::<Nav>();
        // Everything still offered, but only the latest few that no longer are, unless asked for all of them.
        let mut all = use_state(|| false);
        let hidden: Vec<&str> = if *all.read() {
            vec![]
        } else {
            self.files
                .iter()
                .filter(|f| f.stopped)
                .skip(PAST_FILES)
                .map(|f| f.id.as_str())
                .collect()
        };
        let shown: Vec<&FileView> = self
            .files
            .iter()
            .filter(|f| !hidden.contains(&f.id.as_str()))
            .collect();
        let more = self.files.len() - shown.len();
        ScrollView::new()
            .expanded()
            .spacing(Dim::SPACE3)
            .child(
                card().child(
                    card_body(Dim::SPACE3).child(
                        rect()
                            .horizontal()
                            .width(Size::fill())
                            .content(Content::flex())
                            .spacing(Dim::SPACE2)
                            .child(
                                Btn::primary("File")
                                    .icon(Icon::File)
                                    .expanded()
                                    .on_press(move |_| nav.pick("file")),
                            )
                            .child(
                                Btn::secondary("Media")
                                    .icon(Icon::Image)
                                    .expanded()
                                    .on_press(move |_| nav.pick("media")),
                            )
                            // Android's picker offers apps; the desktop's offers folders.
                            .child(if d.touch {
                                Btn::secondary("App")
                                    .icon(Icon::Apps)
                                    .expanded()
                                    .on_press(move |_| nav.pick("app"))
                            } else {
                                Btn::secondary("Folder")
                                    .icon(Icon::Folder)
                                    .expanded()
                                    .on_press(move |_| nav.pick("folder"))
                            }),
                    ),
                ),
            )
            .children(shown.into_iter().map(|f| {
                FileCard {
                    gid: self.gid.clone(),
                    file: f.clone(),
                    key: DiffKey::from(&f.id),
                }
                .into_element()
            }))
            .maybe(more > 0, |el| {
                el.child(
                    Btn::ghost(format!("Show {more} more"))
                        .icon(Icon::ChevronDown)
                        .on_press(move |_| all.set(true)),
                )
            })
            .maybe(self.files.is_empty(), |el| {
                el.child(hint_center("Nothing offered yet."))
            })
    }
}

#[derive(PartialEq)]
struct FileCard {
    gid: String,
    file: FileView,
    key: DiffKey,
}

impl Component for FileCard {
    fn render(&self) -> impl IntoElement {
        let (c, d) = look();
        let nav = use_consume::<Nav>();
        let f = &self.file;
        let backend = nav.backend();
        let downloading = f.progress.is_some() && !f.preparing;
        let can_download = downloadable(f);
        let (done, total) = f.progress.unwrap_or((0, f.size));
        let progress = if total == 0 {
            0.
        } else {
            done as f32 / total as f32
        };
        let progress_label = if f.preparing {
            format!(
                "Preparing: {} of {}",
                format::size(done),
                format::size(total)
            )
        } else {
            format!("{} of {}", format::size(done), format::size(total))
        };
        let saved_to = f.saved_to.as_ref().map(|p| p.display().to_string());
        let can_host = !f.mine && f.have && !f.stopped && !f.hosting && saved_to.is_some();
        // Where we saved someone else's file, to find it next to the others in the file manager.
        let reveal = saved_to.clone().filter(|_| !f.mine);
        let hosting = f.hosting && !f.stopped;
        let can_stop = f.mine && !f.stopped && !f.preparing;
        // Who got it: a badge while it is offered, then part of the details.
        let got = (f.audience > 0).then(|| format!("{}/{}", f.downloaded_by.len(), f.audience));
        // A folder's size is only known once it has been gone through.
        let size = if f.preparing && f.size == 0 {
            "…".to_owned()
        } else {
            format::size(f.size)
        };
        let meta = format!(
            "{size} · {} · {}{}",
            if f.mine {
                "you".to_owned()
            } else {
                f.from_name.clone()
            },
            format::time(f.ts),
            got.as_ref()
                .filter(|_| f.stopped)
                .map(|g| format!(" · {g}"))
                .unwrap_or_default()
        );
        let tile = match f.kind.as_str() {
            "media" => Icon::Image,
            "apk" => Icon::Apps,
            "folder" => Icon::Folder,
            _ => Icon::File,
        };
        let status = match () {
            _ if f.preparing => Some(("Preparing", Tone::Active)),
            _ if f.stopped => None,
            _ if f.mine => Some(("Offering", Tone::Active)),
            _ if hosting => Some(("Hosting", Tone::Active)),
            _ if f.have => Some(("Downloaded", Tone::Ok)),
            _ if downloading => Some(("Downloading", Tone::Active)),
            _ if f.on_hold => Some(("On hold", Tone::Muted)),
            _ if !can_download => Some(("Sender offline", Tone::Warn)),
            _ => None,
        };
        let audience = got.filter(|_| !f.stopped).map(|g| {
            let tone = match f.downloaded_by.len() {
                0 => Tone::Error,
                n if n >= f.audience => Tone::Ok,
                _ => Tone::Warn,
            };
            (g, tone)
        });
        let has_actions = status.is_some()
            || audience.is_some()
            || f.can_hold
            || can_download
            || can_host
            || reveal.is_some()
            || hosting
            || can_stop
            || f.can_reoffer;

        let act = |f: fn(&flipflop::core::Core, &str, &str) -> anyhow::Result<()>| {
            let (backend, gid, id) = (backend.clone(), self.gid.clone(), self.file.id.clone());
            move |_| backend.run(|core| f(core, &gid, &id))
        };
        let (gid, id) = (self.gid.clone(), f.id.clone());

        // Taking a file off the list: from a right-click menu where there is one, from a button on
        // the phone layout (and on touch screens, which have no right click to find it with).
        let removable = f.can_remove;
        let remove = act(|core, gid, id| core.remove_file(gid, id));
        let menu_remove = remove.clone();

        // Our copy, wherever it came from, opens from its picture, its name and its details.
        let is_folder = f.kind == "folder";
        let open = |el: Rect| match saved_to.clone() {
            Some(path) => el.cursor(CursorIcon::Pointer).on_press(move |_| {
                if is_folder {
                    flipflop::platform::open_folder(&path)
                } else {
                    flipflop::platform::open_file(&path)
                }
            }),
            None => el,
        };
        let (tint, ink) = if f.stopped {
            (c.chip_bg, c.text_faint)
        } else {
            (c.accent_soft, c.accent_text)
        };
        let picture = f
            .saved_to
            .clone()
            .filter(|_| f.size <= THUMBNAIL_MAX && is_picture(&f.name))
            .map(|path| {
                Thumbnail {
                    path,
                    icon: tile,
                    size: 40.,
                    tint,
                    ink,
                }
                .into_element()
            })
            .unwrap_or_else(|| icon_tile(tile, 40., tint, ink).into_element());

        card()
            .maybe(removable && !d.touch, |el| {
                el.on_secondary_down(move |_| {
                    let remove = menu_remove.clone();
                    ContextMenu::open_from_down(
                        Menu::new().child(
                            MenuButton::new()
                                .on_press(move |_| {
                                    remove(());
                                    ContextMenu::close();
                                })
                                .child("Remove from the list"),
                        ),
                    );
                })
            })
            .child(
                card_body(Dim::SPACE2)
                    .child(
                        rect()
                            .horizontal()
                            .width(Size::fill())
                            .content(Content::flex())
                            .spacing(Dim::SPACE3)
                            .child(open(rect().child(picture)))
                            .child(open(
                                rect()
                                    .width(Size::flex(1.))
                                    .spacing(2.)
                                    .child(txt(
                                        f.name.clone(),
                                        d.font_md(),
                                        if f.stopped {
                                            c.text_muted
                                        } else {
                                            c.text_strong
                                        },
                                        650,
                                    ))
                                    .child(txt(meta, d.font_sm(), c.text_muted, 400))
                                    .maybe(!f.hosts.is_empty() && !f.stopped, |el| {
                                        el.child(txt(
                                            format!("Also from {}", f.hosts.join(", ")),
                                            d.font_sm(),
                                            c.text_muted,
                                            400,
                                        ))
                                    }),
                            ))
                            .maybe(removable && (d.phone || d.touch), |el| {
                                el.child(IconButton::new(Icon::Trash, remove).danger())
                            }),
                    )
                    .maybe(downloading || f.preparing, |el| {
                        el.child(
                            rect()
                                .width(Size::fill())
                                .spacing(4.)
                                .child(progress_bar(progress))
                                .child(txt(progress_label, d.font_xs(), c.text_faint, 400)),
                        )
                    })
                    .children(f.sending.iter().map(|s| {
                        let p = if s.total == 0 {
                            0.
                        } else {
                            s.done as f32 / s.total as f32
                        };
                        rect()
                            .width(Size::fill())
                            .spacing(4.)
                            .child(progress_bar(p))
                            .child(txt(
                                format!(
                                    "Sending to {}: {} of {}",
                                    s.to,
                                    format::size(s.done),
                                    format::size(s.total)
                                ),
                                d.font_xs(),
                                c.text_faint,
                                400,
                            ))
                            .into_element()
                    }))
                    .map(f.error.clone().filter(|_| !downloading), |el, err| {
                        el.child(txt(err, d.font_sm(), c.error, 400))
                    })
                    .map(saved_to.clone().filter(|_| !f.mine), |el, path| {
                        el.child(txt(
                            format!("Saved to {path}"),
                            d.font_xs(),
                            c.text_faint,
                            400,
                        ))
                    })
                    .map(f.shared_from.as_ref(), |el, path| {
                        el.child(txt(
                            format!("Offered from {}", path.display()),
                            d.font_xs(),
                            c.text_faint,
                            400,
                        ))
                    })
                    .maybe(has_actions, |el| {
                        el.child(
                            rect()
                                .horizontal()
                                .width(Size::fill())
                                .content(Content::flex())
                                .spacing(Dim::SPACE2)
                                .cross_align(Alignment::Center)
                                .child(
                                    rect()
                                        .horizontal()
                                        .width(Size::flex(1.))
                                        .spacing(Dim::SPACE2)
                                        .map(status, |el, (s, tone)| el.child(badge(s, tone)))
                                        .map(audience, |el, (s, tone)| el.child(badge(s, tone))),
                                )
                                .maybe(f.can_hold, |el| {
                                    el.child(
                                        Btn::secondary(if downloading { "Cancel" } else { "Hold" })
                                            .on_press(act(|core, gid, id| core.hold_file(gid, id))),
                                    )
                                })
                                .maybe(can_download, |el| {
                                    let (backend, gid, id) =
                                        (backend.clone(), gid.clone(), id.clone());
                                    el.child(
                                        Btn::primary(if f.error.is_some() {
                                            "Retry"
                                        } else {
                                            "Download"
                                        })
                                        .icon(Icon::ArrowDown)
                                        .on_press(
                                            move |_| backend.download_file(gid.clone(), id.clone()),
                                        ),
                                    )
                                })
                                .maybe(can_host, |el| {
                                    el.child(
                                        Btn::secondary("Host it too")
                                            .icon(Icon::Share)
                                            .on_press(act(|core, gid, id| core.host_file(gid, id))),
                                    )
                                })
                                .map(reveal, |el, path| {
                                    el.child(
                                        Btn::secondary("Show in folder")
                                            .icon(Icon::Folder)
                                            .on_press(move |_| {
                                                flipflop::platform::show_in_folder(&path)
                                            }),
                                    )
                                })
                                .maybe(hosting, |el| {
                                    el.child(
                                        Btn::secondary("Stop hosting").on_press(act(
                                            |core, gid, id| core.unhost_file(gid, id),
                                        )),
                                    )
                                })
                                .maybe(can_stop, |el| {
                                    el.child(
                                        Btn::danger("Stop offering")
                                            .on_press(act(|core, gid, id| core.stop_file(gid, id))),
                                    )
                                })
                                .maybe(f.can_reoffer, |el| {
                                    let (backend, gid, id) =
                                        (backend.clone(), gid.clone(), id.clone());
                                    el.child(Btn::secondary("Offer").on_press(move |_| {
                                        backend.reoffer_file(gid.clone(), id.clone())
                                    }))
                                }),
                        )
                    }),
            )
    }

    fn render_key(&self) -> DiffKey {
        self.key.clone().or(self.default_key())
    }
}

/// Whether a file's card offers its Download (or Retry) button: it is someone else's, not here
/// yet, still offered, not moving, and either someone who has it is online or it is on hold — a
/// held file is only fetched again when asked for, so it keeps the button even with nobody online.
fn downloadable(f: &FileView) -> bool {
    let downloading = f.progress.is_some() && !f.preparing;
    !f.mine && !f.have && !f.stopped && !downloading && (f.source_online || f.on_hold)
}

/// Pictures bigger than this keep their icon: decoding them would take too long.
const THUMBNAIL_MAX: u64 = 40 * 1024 * 1024;

/// A file Skia can show, by its name.
fn is_picture(name: &str) -> bool {
    let ext = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    matches!(
        ext.as_str(),
        "jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp"
    )
}

thread_local! {
    /// Thumbnails already made, by path; `None` for a file that could not be shown.
    static THUMBNAILS: RefCell<HashMap<PathBuf, Option<ImageHandle>>> = RefCell::default();
}

/// A picture of ours, in place of its file's icon (shown until it is ready, or if it can't be).
#[derive(PartialEq)]
struct Thumbnail {
    path: PathBuf,
    icon: Icon,
    size: f32,
    tint: Color,
    ink: Color,
}

impl Component for Thumbnail {
    fn render(&self) -> impl IntoElement {
        let mut made = use_state(|| THUMBNAILS.with(|t| t.borrow().get(&self.path).cloned()));
        let (path, px) = (self.path.clone(), (self.size * 3.) as i32);
        use_hook(move || {
            if made.peek().is_none() {
                spawn(async move {
                    let rgba = thread({
                        let path = path.clone();
                        move || thumbnail(&path, px)
                    })
                    .await;
                    let handle = rgba.and_then(|rgba| {
                        ImageHandle::from_rgba(px as u32, px as u32, rgba.into(), AlphaType::Premul)
                    });
                    THUMBNAILS.with(|t| {
                        let mut t = t.borrow_mut();
                        if t.len() > 200 {
                            t.clear();
                        }
                        t.insert(path, handle.clone());
                    });
                    made.set(Some(handle));
                });
            }
        });
        match made.read().clone().flatten() {
            Some(handle) => rect()
                .width(Size::px(self.size))
                .height(Size::px(self.size))
                .corner_radius(self.size * 0.3)
                .overflow(Overflow::Clip)
                .child(image(handle).width(Size::fill()).height(Size::fill())),
            None => icon_tile(self.icon, self.size, self.tint, self.ink),
        }
    }

    fn render_key(&self) -> DiffKey {
        DiffKey::from(&self.path.display().to_string())
    }
}

/// The middle square of the picture at `path`, `px` pixels wide, as premultiplied RGBA.
fn thumbnail(path: &Path, px: i32) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    flipflop::core::open_source(path)
        .ok()?
        .read_to_end(&mut bytes)
        .ok()?;
    let picture = SkImage::from_encoded(SkData::new_copy(&bytes))?;
    drop(bytes);
    // Mipmaps, so a big photo shrinks smoothly.
    let picture = picture
        .make_raster_image(None, None)?
        .with_default_mipmaps()?;
    let (w, h) = (picture.width() as f32, picture.height() as f32);
    let scale = px as f32 / w.min(h);
    let (dw, dh) = (w * scale, h * scale);
    let mut surface = raster_n32_premul((px, px))?;
    surface.canvas().draw_image_rect_with_sampling_options(
        &picture,
        None,
        SkRect::from_xywh((px as f32 - dw) / 2., (px as f32 - dh) / 2., dw, dh),
        SamplingOptions::new(FilterMode::Linear, MipmapMode::Linear),
        &Paint::default(),
    );
    let info = ImageInfo::new((px, px), ColorType::RGBA8888, AlphaType::Premul, None);
    let mut rgba = vec![0; (px * px * 4) as usize];
    surface
        .read_pixels(&info, &mut rgba, px as usize * 4, (0, 0))
        .then_some(rgba)
}

// ---- texts -----------------------------------------------------------------------------------

/// Where a group's unsent text waits between runs (Android restarts apps at will).
fn draft_path(data_dir: &Path, gid: &str) -> PathBuf {
    data_dir.join("drafts").join(gid)
}

fn load_draft(data_dir: &Path, gid: &str) -> String {
    std::fs::read_to_string(draft_path(data_dir, gid)).unwrap_or_default()
}

/// Keep `text` as the group's draft; empty text forgets it. Written aside and renamed, so a kill
/// mid-write cannot leave half a draft behind.
fn save_draft(data_dir: &Path, gid: &str, text: &str) {
    let path = draft_path(data_dir, gid);
    if text.is_empty() {
        let _ = std::fs::remove_file(path);
        return;
    }
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let aside = path.with_extension("tmp");
    if std::fs::write(&aside, text).is_ok() {
        let _ = std::fs::rename(&aside, &path);
    }
}

#[derive(PartialEq)]
struct TextsTab {
    gid: String,
    texts: Vec<TextView>,
}

impl Component for TextsTab {
    fn render(&self) -> impl IntoElement {
        let nav = use_consume::<Nav>();
        let dir = nav.backend().data_dir().to_owned();
        let gid = self.gid.clone();
        let shown = dir.clone();
        let shown_gid = gid.clone();
        let mut draft = use_state(move || load_draft(&shown, &shown_gid));
        let send = {
            let (dir, gid) = (dir.clone(), gid.clone());
            move |_| {
                let text = draft.peek().clone();
                if text.is_empty() {
                    return;
                }
                nav.backend().run(|core| core.send_text(&gid, &text));
                draft.set(String::new());
                // Settled: drop a save still waiting on the field, and clear it now, so the sent
                // text cannot come back.
                let field = format!("draft:{gid}");
                let (dir, gid) = (dir.clone(), gid.clone());
                nav.backend()
                    .settled(&field, move || save_draft(&dir, &gid, ""));
            }
        };
        let typed = {
            let (dir, gid) = (dir.clone(), gid.clone());
            move |text: String| {
                let (dir, gid) = (dir.clone(), gid.clone());
                let saved = text.clone();
                nav.backend()
                    .after_typing(format!("draft:{gid}"), TYPING_PAUSE, move || {
                        save_draft(&dir, &gid, &saved)
                    });
                draft.set(text)
            }
        };
        let pasted = move |_| {
            draft.write().push_str(&flipflop::platform::paste_text());
            let text = draft.peek().clone();
            let (dir, gid) = (dir.clone(), gid.clone());
            nav.backend().settled(&format!("draft:{gid}"), move || {
                save_draft(&dir, &gid, &text)
            });
        };
        ScrollView::new()
            .expanded()
            .spacing(Dim::SPACE3)
            .child(
                card().child(
                    card_body(Dim::SPACE2)
                        .child(area(
                            draft,
                            "A link, a code, anything to paste on the other devices…",
                            typed,
                        ))
                        .child(
                            actions()
                                .child(
                                    Btn::secondary("Paste")
                                        .icon(Icon::Clipboard)
                                        .on_press(pasted),
                                )
                                .child(
                                    Btn::primary("Send")
                                        .icon(Icon::Send)
                                        .enabled(!draft.read().is_empty())
                                        .on_press(send),
                                ),
                        ),
                ),
            )
            .children(self.texts.iter().map(|t| text_card(t, &self.gid, nav)))
            .maybe(self.texts.is_empty(), |el| {
                el.child(hint_center("Nothing sent or received yet."))
            })
    }

    /// A page for another group gets its own draft, not the one still in the field.
    fn render_key(&self) -> DiffKey {
        DiffKey::from(&self.gid)
    }
}

fn text_card(t: &TextView, gid: &str, nav: Nav) -> Element {
    let (c, d) = look();
    let (gid, id, text) = (gid.to_owned(), t.id.clone(), t.text.clone());
    let (open, copied) = (text.clone(), text.clone());
    let body = match format::parse_shared_peer(&text) {
        Some(shared) => SharedPeerCard { shared }.into_element(),
        None => format::links(&text)
            .into_iter()
            .fold(SelectableText::new(), |el, (piece, link)| {
                if link {
                    el.child(link_label(piece, d.font_md(), c.accent_text))
                } else {
                    el.span(Span::new(piece.to_owned()))
                }
            })
            .font_size(d.font_md())
            .color(c.text_strong)
            .width(Size::fill())
            .into_element(),
    };
    card()
        .key(&t.id)
        .child(
            card_body(Dim::SPACE2)
                // Everything here is plain text, so let it be selected (and copied) like one.
                .child(
                    rect()
                        .horizontal()
                        .width(Size::fill())
                        .content(Content::flex())
                        .spacing(Dim::SPACE2)
                        .cross_align(Alignment::Center)
                        .child(
                            SelectableText::new()
                                .span(Span::new(if t.mine {
                                    format!("{} (you)", t.name)
                                } else {
                                    t.name.clone()
                                }))
                                .font_size(d.font_sm())
                                .color(c.accent_text)
                                .font_weight(650)
                                .max_lines(1)
                                .width(Size::flex(1.)),
                        )
                        .child(
                            SelectableText::new()
                                .span(Span::new(format::time(t.ts)))
                                .font_size(d.font_xs())
                                .color(c.text_faint),
                        ),
                )
                .child(body)
                .child(
                    actions()
                        .maybe(t.mine, |el| {
                            el.child(
                                IconButton::new(Icon::Trash, move |_| {
                                    nav.backend().run(|core| core.delete_text(&gid, &id))
                                })
                                .danger(),
                            )
                        })
                        .maybe(format::is_link(&t.text), |el| {
                            el.child(
                                Btn::secondary("Open")
                                    .icon(Icon::Open)
                                    .on_press(move |_| flipflop::platform::open_url(open.trim())),
                            )
                        })
                        .child(
                            Btn::secondary("Copy")
                                .icon(Icon::Copy)
                                .on_press(move |_| copy(nav, &copied)),
                        ),
                ),
        )
        .into_element()
}

/// A link inside a text, flowing with it, that opens in the browser when pressed.
fn link_label(url: &str, size: f32, color: Color) -> Element {
    let open = url.to_owned();
    rect()
        .cursor(CursorIcon::Pointer)
        .on_press(move |_| flipflop::platform::open_url(&open))
        .child(
            label()
                .text(url.to_owned())
                .font_size(size)
                .color(color)
                .text_decoration(TextDecoration::Underline),
        )
        .into_element()
}

/// A peer someone shared in a text: who it is, and the way to pair with it from here.
#[derive(PartialEq)]
struct SharedPeerCard {
    shared: format::SharedPeer,
}

impl Component for SharedPeerCard {
    fn render(&self) -> impl IntoElement {
        let (c, d) = look();
        let nav = use_consume::<Nav>();
        let peers = use_radio::<Model, Channel>(Channel::Peers);
        let me = use_radio::<Model, Channel>(Channel::Me);
        let s = &self.shared;
        let relay = s.relay.clone();
        let id = s.key.parse::<EndpointId>().ok();
        let short = id.map_or_else(|| s.key.clone(), |id| id.fmt_short().to_string());
        let subtitle = match &s.alias {
            Some(_) => format!("{} · {short}", s.name),
            None => short,
        };
        let m = peers.read();
        let known = id.and_then(|id| m.peers.iter().find(|p| p.id == id));
        let action: Element = match (id, known) {
            (None, _) => hint("Not a key FlipFlop can use.").into_element(),
            (Some(_), _) if me.read().id == s.key => hint("This is you.").into_element(),
            (Some(_), Some(p)) if p.pair_group.is_some() => {
                let gid = p.pair_group.clone().unwrap();
                Btn::secondary("Open")
                    .icon(Icon::Open)
                    .on_press(move |_| nav.open_group(&gid, None))
                    .into_element()
            }
            (Some(id), _) => Btn::primary("Pair")
                .icon(Icon::Plus)
                .on_press(move |_| nav.backend().connect_shared(id, relay.clone()))
                .into_element(),
        };
        rect()
            .horizontal()
            .width(Size::fill())
            .content(Content::flex())
            .spacing(Dim::SPACE3)
            .cross_align(Alignment::Center)
            .child(icon(Icon::Person, 18., c.text_muted))
            .child(
                rect()
                    .width(Size::flex(1.))
                    .spacing(3.)
                    .child(
                        txt(
                            s.alias.clone().unwrap_or_else(|| s.name.clone()),
                            d.font_lg(),
                            c.text_strong,
                            650,
                        )
                        .elide(),
                    )
                    .child(txt(subtitle, d.font_xs(), c.text_faint, 400).elide()),
            )
            .child(action)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_on_hold_offers_download() {
        // Held: nobody who has it may be online, but it is the only way to ask for it again.
        let held = FileView {
            on_hold: true,
            ..FileView::default()
        };
        assert!(downloadable(&held));
        let online = FileView {
            source_online: true,
            ..FileView::default()
        };
        assert!(downloadable(&online));
        // Nothing to fetch from and not held: the card only says the sender is offline.
        assert!(!downloadable(&FileView::default()));
        // Already moving, or ours, or here: no button.
        let moving = FileView {
            progress: Some((1, 2)),
            source_online: true,
            ..FileView::default()
        };
        assert!(!downloadable(&moving));
        let mine = FileView {
            mine: true,
            ..FileView::default()
        };
        assert!(!downloadable(&mine));
        let have = FileView {
            have: true,
            ..FileView::default()
        };
        assert!(!downloadable(&have));
    }

    #[test]
    fn drafts_are_kept_per_group_until_sent() {
        let dir = std::env::temp_dir().join(format!("flipflop-drafts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(load_draft(&dir, "aa"), "", "no draft yet");
        save_draft(&dir, "aa", "a link");
        save_draft(&dir, "bb", "for another group");
        // A restart reads back what was typed.
        assert_eq!(load_draft(&dir, "aa"), "a link");
        assert_eq!(load_draft(&dir, "bb"), "for another group");
        // Sending empties only that group's draft.
        save_draft(&dir, "aa", "");
        assert_eq!(load_draft(&dir, "aa"), "");
        assert_eq!(load_draft(&dir, "bb"), "for another group");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

// ---- apps ------------------------------------------------------------------------------------

/// A running app: its wasm, its document and its hypereffect interface.
#[derive(PartialEq)]
struct AppTab {
    gid: String,
    tab: TabView,
}

impl Component for AppTab {
    fn render(&self) -> impl IntoElement {
        let nav = use_consume::<Nav>();
        let rev = use_state(|| 0u64);
        let session = use_hook(|| {
            let Some(app) = &self.tab.app else {
                return Err("This tab is not an app.".to_owned());
            };
            Session::open(
                nav.backend().clone(),
                self.gid.clone(),
                self.tab.id.clone(),
                app.hash.clone(),
            )
            .map(|session| Rc::new(RefCell::new(session)))
        });
        match &session {
            Ok(session) => HyperView {
                session: session.clone(),
                rev,
            }
            .into_element(),
            Err(err) => error_card(err),
        }
    }
}

fn error_card(message: &str) -> Element {
    let (c, d) = look();
    card()
        .child(
            card_body(Dim::SPACE3)
                .child(txt(
                    "This app could not run",
                    d.font_lg(),
                    c.text_strong,
                    700,
                ))
                .child(txt(message, d.font_sm(), c.error, 400)),
        )
        .into_element()
}

/// An app's tab while its wasm is still being fetched.
fn app_tab(t: &TabView) -> Rect {
    let (c, d) = look();
    let Some(app) = &t.app else { return rect() };
    let status = match (app.ready, app.progress, &app.error) {
        (true, ..) => Some(("ready".to_owned(), Tone::Ok)),
        (_, Some((done, total)), _) => Some((
            format!("fetching {}%", (done * 100).checked_div(total).unwrap_or(0)),
            Tone::Active,
        )),
        _ if !app.source_online => Some(("waiting for someone who has it".to_owned(), Tone::Warn)),
        (_, _, Some(err)) => Some((err.clone(), Tone::Error)),
        _ => Some(("fetching".to_owned(), Tone::Active)),
    };
    card().child(
        card_body(Dim::SPACE3)
            .padding(Dim::SPACE5)
            .cross_align(Alignment::Center)
            .child(icon_tile(Icon::Apps, 56., c.accent_soft, c.accent_text))
            .child(txt(t.title.clone(), d.font_lg(), c.text_strong, 700))
            .child(txt(app_detail(t), d.font_sm(), c.text_muted, 400))
            .map(status, |el, (s, tone)| el.child(badge(s, tone)))
            .child(
                txt(
                    "Every device in the group fetches this app and shares it with the others. It will run here as soon as its WebAssembly is on this device.",
                    d.font_md(),
                    c.text_muted,
                    400,
                )
                .width(Size::fill())
                .text_align(TextAlign::Center),
            ),
    )
}

/// An app's "120 KB · added by Bob".
fn app_detail(t: &TabView) -> String {
    t.app
        .as_ref()
        .map(|a| format!("{} · added by {}", format::size(a.size), a.from_name))
        .unwrap_or_default()
}

// ---- info ------------------------------------------------------------------------------------

#[derive(PartialEq)]
struct InfoTab {
    gid: String,
}

impl Component for InfoTab {
    fn render(&self) -> impl IntoElement {
        let nav = use_consume::<Nav>();
        let peers = use_radio::<Model, Channel>(Channel::Peers);
        let groups = use_radio::<Model, Channel>(Channel::Groups);
        let _ = peers.read();
        let mut confirm_leave = use_state(|| false);
        let confirm_delete = use_state(|| None::<String>);
        let mut doc_json = use_state(|| None::<String>);
        let m = groups.read();
        let Some(info) = m.group(&self.gid) else {
            return rect().into_element();
        };
        let view = m.views.get(&self.gid).cloned().unwrap_or_default();
        let peer = info.with.and_then(|w| m.peers.iter().find(|p| p.id == w));

        let mut items: Vec<Element> = vec![];
        match peer {
            Some(peer) => items.extend(peer_section(peer, &m, nav)),
            None => {
                items.extend(rename_section(info, nav));
                items.extend(members_section(info, &m, nav));
            }
        }
        items.extend(tabs_section(&view, &self.gid, nav, confirm_delete));
        items.extend(device_section(info, nav));
        items.extend(debug_section(&self.gid, &mut doc_json, nav));
        if info.with.is_none() {
            items.extend(guest_section(info, nav));
            items.extend(leave_section(info, nav, &mut confirm_leave));
        }
        ScrollView::new()
            .expanded()
            .spacing(Dim::SPACE3)
            .children(items)
            .into_element()
    }
}

fn peer_section(peer: &Peer, m: &Model, nav: Nav) -> Vec<Element> {
    let (c, d) = look();
    let badges = rect()
        .horizontal()
        .spacing(4.)
        .child(if peer.mutual() {
            badge("paired", Tone::Ok)
        } else {
            badge("waiting for them", Tone::Muted)
        })
        .child(if peer.connected {
            badge("connected", Tone::Ok)
        } else {
            badge("offline", Tone::Muted)
        })
        .maybe(peer.lan, |el| el.child(badge("LAN", Tone::Active)))
        .maybe(peer.ble, |el| el.child(badge("Bluetooth", Tone::Warn)));
    let id = peer.id;
    let edit = rename_peer(peer);
    let invitable: Vec<(String, String)> = m
        .invitable(id)
        .iter()
        .map(|g| (g.id.clone(), group_title(g)))
        .collect();
    let choice = nav
        .ui
        .read()
        .invite_choice
        .min(invitable.len().saturating_sub(1));
    let mut ui = nav.ui;
    vec![
        overline("PEER").into_element(),
        card()
            .child(
                card_body(Dim::SPACE3)
                    .horizontal()
                    .content(Content::flex())
                    .cross_align(Alignment::Center)
                    .child(
                        rect()
                            .width(Size::flex(1.))
                            .spacing(3.)
                            .child(txt(peer_title(peer), d.font_lg(), c.text_strong, 650).elide())
                            .child(txt(peer_subtitle(peer), d.font_xs(), c.text_faint, 400).elide())
                            .child(badges),
                    )
                    .child(
                        rect()
                            .horizontal()
                            .spacing(Dim::SPACE2)
                            .child(Btn::secondary("Rename").icon(Icon::Edit).on_press(move |_| nav.edit(Some(edit.clone()))))
                            .child(Btn::ghost("Unpair").on_press(move |_| nav.backend().run(|core| Ok(core.unpair(id))))),
                    ),
            )
            .into_element(),
        overline("INVITE TO A GROUP").into_element(),
        card()
            .child(card_body(Dim::SPACE2).map(
                (!invitable.is_empty()).then_some(invitable.clone()),
                |el, groups| {
                    let (gid, selected) = groups[choice].clone();
                    let title = selected.clone();
                    el.child(
                        Select::new().selected_item(selected).children(groups.into_iter().enumerate().map(
                            |(i, (_, title))| {
                                MenuItem::new()
                                    .selected(i == choice)
                                    .on_press(move |_| ui.write().invite_choice = i)
                                    .child(title)
                                    .into_element()
                            },
                        )),
                    )
                    .child(Btn::primary("Invite").icon(Icon::Plus).on_press(move |_| {
                        nav.backend().run(|core| Ok(core.add_to_group(&gid, id)));
                        nav.toast(format!("Invited to {title}"));
                    }))
                },
            ))
            .maybe(invitable.is_empty(), |el| {
                el.child(card_body(0.).child(hint(
                    "No group to invite them to: create a group first, or they are in all of yours already.",
                )))
            })
            .into_element(),
        overline("SHARE WITH A PEER").into_element(),
        share_card(peer, m, nav),
    ]
}

/// Send this peer to another paired peer, as a text on their page they can pair from.
fn share_card(peer: &Peer, m: &Model, nav: Nav) -> Element {
    let others: Vec<(String, String)> = m
        .paired_peers()
        .filter(|p| p.id != peer.id)
        .filter_map(|p| Some((p.pair_group.clone()?, peer_title(p))))
        .collect();
    let choice = nav
        .ui
        .read()
        .share_choice
        .min(others.len().saturating_sub(1));
    let mut ui = nav.ui;
    let id = peer.id;
    let shared = format::SharedPeer {
        key: id.to_string(),
        name: peer.name.clone(),
        alias: peer.alias.clone(),
        relay: None,
    };
    card()
        .child(card_body(Dim::SPACE2).map(
            (!others.is_empty()).then_some(others.clone()),
            |el, others| {
                let (gid, selected) = others[choice].clone();
                let title = selected.clone();
                el.child(Select::new().selected_item(selected).children(
                    others.into_iter().enumerate().map(|(i, (_, title))| {
                        MenuItem::new()
                            .selected(i == choice)
                            .on_press(move |_| ui.write().share_choice = i)
                            .child(title)
                            .into_element()
                    }),
                ))
                .child(Btn::primary("Share").icon(Icon::Send).on_press(move |_| {
                    nav.backend().run(|core| {
                        let relay = core.relay_of(id);
                        let text = format::shared_peer(&format::SharedPeer {
                            relay,
                            ..shared.clone()
                        });
                        core.send_text(&gid, &text)
                    });
                    nav.toast(format!("Shared with {title}"));
                }))
            },
        ))
        .maybe(others.is_empty(), |el| {
            el.child(card_body(0.).child(hint(
                "No one to share them with: pair with another peer first.",
            )))
        })
        .into_element()
}

fn rename_section(info: &GroupInfo, nav: Nav) -> Vec<Element> {
    let (c, d) = look();
    let edit = Edit {
        kind: EditKind::Group,
        id: info.id.clone(),
        original: info.haiku.clone(),
        text: info.name.clone().unwrap_or_default(),
    };
    vec![
        overline("GROUP").into_element(),
        card()
            .child(
                card_body(Dim::SPACE3)
                    .horizontal()
                    .content(Content::flex())
                    .cross_align(Alignment::Center)
                    .child(
                        rect()
                            .width(Size::flex(1.))
                            .spacing(3.)
                            .child(txt(group_title(info), d.font_lg(), c.text_strong, 650).elide())
                            .maybe(info.name.is_some(), |el| {
                                el.child(
                                    txt(info.haiku.clone(), d.font_xs(), c.text_faint, 400).elide(),
                                )
                            }),
                    )
                    .child(
                        Btn::secondary("Rename")
                            .icon(Icon::Edit)
                            .on_press(move |_| nav.edit(Some(edit.clone()))),
                    ),
            )
            .into_element(),
    ]
}

fn members_section(info: &GroupInfo, m: &Model, nav: Nav) -> Vec<Element> {
    let (c, d) = look();
    let members = m.members(info);
    let candidates: Vec<_> = info
        .candidates
        .iter()
        .filter(|(id, _)| !members.iter().any(|row| row.id == id.to_string()))
        .cloned()
        .collect();
    let row_height = d.control_height() + 12.;
    vec![
        overline(if info.guest.is_some() {
            "GUESTS AND MEMBERS"
        } else {
            "MEMBERS"
        })
        .into_element(),
        card()
            .child(
                card_body(0.)
                    .children(members.iter().map(|row| {
                        rect()
                            .horizontal()
                            .width(Size::fill())
                            .content(Content::flex())
                            .height(Size::px(row_height))
                            .spacing(Dim::SPACE2)
                            .cross_align(Alignment::Center)
                            .child(dot(row.online, 8.))
                            .child(
                                txt(
                                    if row.me {
                                        format!("{} (you)", row.name)
                                    } else {
                                        row.name.clone()
                                    },
                                    d.font_md(),
                                    c.text_strong,
                                    400,
                                )
                                .width(Size::flex(1.))
                                .elide(),
                            )
                            .child(badge(row.status, row.tone))
                            .into_element()
                    }))
                    .maybe(members.is_empty(), |el| el.child(hint("Nobody yet.")))
                    .child(divider())
                    .child(txt("Invite", d.font_sm(), c.text_muted, 400).margin((
                        Dim::SPACE2,
                        0.,
                        0.,
                        0.,
                    )))
                    .children(candidates.iter().map(|(id, name)| {
                        let (gid, id) = (info.id.clone(), *id);
                        rect()
                            .horizontal()
                            .width(Size::fill())
                            .content(Content::flex())
                            .height(Size::px(row_height))
                            .spacing(Dim::SPACE3)
                            .cross_align(Alignment::Center)
                            .child(
                                txt(name.clone(), d.font_md(), c.text_strong, 400)
                                    .width(Size::flex(1.))
                                    .elide(),
                            )
                            .child(Btn::secondary("Invite").on_press(move |_| {
                                nav.backend().run(|core| Ok(core.add_to_group(&gid, id)))
                            }))
                            .into_element()
                    }))
                    .maybe(candidates.is_empty(), |el| {
                        el.child(hint(
                            "Every peer you know is already in, or has been invited.",
                        ))
                    }),
            )
            .into_element(),
    ]
}

/// The group's tabs, the same for every member: anyone shows or hides them, or adds an app.
fn tabs_section(
    view: &GroupView,
    gid: &str,
    nav: Nav,
    confirm_delete: State<Option<String>>,
) -> Vec<Element> {
    let mut confirm_delete = confirm_delete;
    let mut rows: Vec<Element> = vec![];
    for (i, t) in view.tabs.iter().enumerate() {
        if i > 0 {
            rows.push(divider().into_element());
        }
        let hint = match t.id.as_str() {
            "files" => "Files offered to the group.".to_owned(),
            "texts" => "Links, codes and snippets sent to the group.".to_owned(),
            "pad" => "A text everyone edits together.".to_owned(),
            "music" => {
                "Songs to play from whoever offers them, without downloading them.".to_owned()
            }
            _ => app_detail(t),
        };
        let (gid, tab) = (gid.to_owned(), t.id.clone());
        let toggle = ToggleRow::new(t.title.clone(), hint, t.on, {
            let (gid, tab) = (gid.clone(), tab.clone());
            move |on| nav.backend().run(|core| core.set_tab(&gid, &tab, on))
        });
        if t.app.is_none() {
            rows.push(toggle.into_element());
            continue;
        }
        // An app can be deleted, for everyone: the button asks twice.
        let asking = confirm_delete.read().as_deref() == Some(tab.as_str());
        let delete = move |_| {
            if !asking {
                confirm_delete.set(Some(tab.clone()));
                return;
            }
            confirm_delete.set(None);
            nav.backend().run(|core| core.delete_app(&gid, &tab));
        };
        rows.push(
            rect()
                .horizontal()
                .width(Size::fill())
                .content(Content::flex())
                .spacing(Dim::SPACE2)
                .cross_align(Alignment::Center)
                .child(rect().width(Size::flex(1.)).child(toggle))
                .child(if asking {
                    Btn::danger("Delete app?").on_press(delete).into_element()
                } else {
                    IconButton::new(Icon::Trash, delete).danger().into_element()
                })
                .into_element(),
        );
    }
    rows.push(divider().into_element());
    rows.push(
        Btn::secondary("Add an app")
            .icon(Icon::Apps)
            .on_press(move |_| nav.add_app())
            .into_element(),
    );
    vec![
        overline("TABS").into_element(),
        card().child(card_body(Dim::SPACE2).children(rows)).into_element(),
        hint("Tabs are the same for everyone in the group, and anyone can show or hide them. An app is a WebAssembly file, from your device, a link or another group: every device fetches it and shares it with the others.").into_element(),
    ]
}

/// The group's raw Automerge document, as JSON, for debugging.
fn debug_section(gid: &str, doc: &mut State<Option<String>>, nav: Nav) -> Vec<Element> {
    let (c, d) = look();
    let mut doc = *doc;
    let gid = gid.to_owned();
    let json = doc.read().clone();
    let mut body = card_body(Dim::SPACE2).child(
        rect()
            .horizontal()
            .width(Size::fill())
            .content(Content::flex())
            .spacing(Dim::SPACE2)
            .cross_align(Alignment::Center)
            .child(
                rect()
                    .width(Size::flex(1.))
                    .spacing(2.)
                    .child(txt("Raw document", d.font_md(), c.text_strong, 650))
                    .child(txt(
                        "The group's Automerge document as JSON.",
                        d.font_xs(),
                        c.text_muted,
                        400,
                    )),
            )
            .child(
                Btn::secondary(if json.is_some() { "Hide" } else { "Show JSON" }).on_press(
                    move |_| {
                        if doc.peek().is_some() {
                            doc.set(None);
                            return;
                        }
                        let json = nav
                            .backend()
                            .core()
                            .and_then(|core| core.group_json(&gid))
                            .unwrap_or_else(|| "The group's document is not available.".to_owned());
                        doc.set(Some(json));
                    },
                ),
            ),
    );
    if let Some(text) = &json {
        let text_to_copy = text.clone();
        body = body
            .child(
                rect()
                    .width(Size::fill())
                    .padding(Dim::SPACE2)
                    .corner_radius(Dim::RADIUS_SM + 2.)
                    .background(c.inset_bg)
                    .border(
                        Border::new()
                            .fill(c.border_strong)
                            .width(1.)
                            .alignment(BorderAlignment::Inner),
                    )
                    .child(
                        ScrollView::new()
                            .width(Size::fill())
                            .max_height(Size::px(360.))
                            .child(
                                SelectableText::new()
                                    .span(Span::new(text.clone()))
                                    .font_size(d.font_xs())
                                    .color(c.text_strong)
                                    .width(Size::fill()),
                            ),
                    ),
            )
            .child(
                Btn::secondary("Copy JSON")
                    .icon(Icon::Copy)
                    .on_press(move |_| copy(nav, &text_to_copy)),
            );
    }
    vec![
        overline("DEBUG").into_element(),
        card().child(body).into_element(),
    ]
}

fn device_section(info: &GroupInfo, nav: Nav) -> Vec<Element> {
    let setting = |which: u8| {
        let gid = info.id.clone();
        move |on: bool| {
            nav.backend().run(|core| {
                match which {
                    0 => core.set_group_settings(&gid, Some(on), None, None),
                    1 => core.set_group_settings(&gid, None, Some(on), None),
                    _ => core.set_group_settings(&gid, None, None, Some(on)),
                }
                Ok(())
            })
        }
    };
    vec![
        overline("ON THIS DEVICE").into_element(),
        card()
            .child(
                card_body(Dim::SPACE2)
                    .child(ToggleRow::new(
                        "Download every file automatically",
                        "New offers from the group are fetched as soon as the sender is reachable.",
                        info.auto_download,
                        setting(0),
                    ))
                    .child(divider())
                    .child(ToggleRow::new(
                        "Stop offering a file once everybody has it",
                        "Applies to the files you offer. You can always stop one by hand.",
                        info.auto_stop,
                        setting(1),
                    ))
                    .child(divider())
                    .child(ToggleRow::new(
                        "Automatically rehost received files",
                        "Serve the files you download to the rest of the group too, so they stay available when the sender is offline.",
                        info.auto_rehost,
                        setting(2),
                    )),
            )
            .into_element(),
    ]
}

/// One address of a guest link: its QR code, the text and a Copy button.
fn guest_address(title: &str, hint_text: &str, url: String, nav: Nav) -> Element {
    let (c, d) = look();
    let width = Platform::get().current_window().root_size.read().width as f32;
    let size = (width - 2. * d.page_padding() - 2. * d.card_padding()).clamp(120., 220.);
    card()
        .child(
            card_body(Dim::SPACE2)
                .child(txt(title, d.font_md(), c.text_strong, 650))
                .child(hint(hint_text))
                .child(
                    rect()
                        .width(Size::fill())
                        .cross_align(Alignment::Center)
                        .child(qr_code(&url, size)),
                )
                .child(copyable(url.clone()))
                .child(
                    Btn::secondary("Copy link")
                        .icon(Icon::Copy)
                        .on_press(move |_| copy(nav, &url)),
                ),
        )
        .into_element()
}

fn guest_section(info: &GroupInfo, nav: Nav) -> Vec<Element> {
    let guest = info.guest.clone();
    let gid = info.id.clone();
    let uploads_gid = gid.clone();
    let mut items = vec![
        overline("WEB GUESTS").into_element(),
        card()
            .child(
                card_body(Dim::SPACE2)
                    .child(ToggleRow::new(
                        "Allow guests from a browser",
                        "Anyone with the secret link joins this group from a web page, no app needed.",
                        guest.is_some(),
                        move |on| {
                            let gid = gid.clone();
                            nav.backend().run(move |core| {
                                if on {
                                    core.enable_guest_link(&gid, false);
                                } else {
                                    core.disable_guest_link(&gid);
                                }
                                Ok(())
                            })
                        },
                    ))
                    .map(guest.as_ref().map(|g| g.uploads), |el, uploads| {
                        el.child(divider()).child(ToggleRow::new(
                            "Guests can upload files",
                            "Even when off they can still download files, write texts and edit the scratchpad.",
                            uploads,
                            move |on| {
                                let gid = uploads_gid.clone();
                                nav.backend().run(move |core| Ok(core.set_guest_uploads(&gid, on)))
                            },
                        ))
                    }),
            )
            .into_element(),
    ];
    if let Some(g) = guest {
        items.push(match g.lan_url {
            Some(url) => guest_address(
                "Same network",
                "Opens a page served by this device. Works without internet, as long as the guest is on the same Wi-Fi.",
                url,
                nav,
            ),
            None => unavailable("Same network", "Not available because you're not connected to any Wi-Fi networks."),
        });
        items.push(match g.web_url {
            Some(url) => guest_address(
                "Anywhere",
                "Opens the FlipFlop page on the web, uses Iroh to connect to this device.",
                url,
                nav,
            ),
            None => unavailable(
                "Anywhere",
                "Not available because you're not connected to the internet.",
            ),
        });
        items.push(hint("Anyone with a link joins the group and can do things in it. Only share it with people you trust.").into_element());
    }
    items
}

fn unavailable(title: &str, why: &str) -> Element {
    let (c, d) = look();
    card()
        .child(
            card_body(Dim::SPACE2)
                .child(txt(title, d.font_md(), c.text_strong, 650))
                .child(hint(why)),
        )
        .into_element()
}

fn leave_section(info: &GroupInfo, nav: Nav, confirm: &mut State<bool>) -> Vec<Element> {
    let mut confirm = *confirm;
    let guest = info.guest.is_some();
    let gid = info.id.clone();
    let closing = if guest { "Close link" } else { "Leave group" };
    vec![
        overline("LEAVE").into_element(),
        card()
            .child(
                card_body(Dim::SPACE2)
                    .child(hint(if guest {
                        "Closing the link disconnects its guests and keeps the group, with its members and files."
                    } else {
                        "Leaving removes the group from this device only. Downloaded files are not affected."
                    }))
                    // Leaving needs a second press.
                    .child(
                        Btn::danger(if *confirm.read() { "Confirm" } else { closing })
                            .icon(Icon::Trash)
                            .on_press(move |_| {
                                if !*confirm.peek() {
                                    confirm.set(true);
                                    return;
                                }
                                confirm.set(false);
                                let gid = gid.clone();
                                if guest {
                                    nav.backend().run(move |core| Ok(core.disable_guest_link(&gid)));
                                } else {
                                    nav.close_group();
                                    nav.backend().run(move |core| Ok(core.delete_group(&gid)));
                                }
                            }),
                    ),
            )
            .into_element(),
    ]
}
