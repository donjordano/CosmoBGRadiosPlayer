use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use cosmic::app::{Core, Task};
use cosmic::iced::window::Id;
use cosmic::iced::{Alignment, Background, Border, Color, ContentFit, Length, Rectangle, Subscription, time};
use cosmic::surface::action::{app_popup, destroy_popup};
use cosmic::widget::{self, button, icon, text};
use cosmic::iced::core::text::{Ellipsize, EllipsizeHeightLimit};
use cosmic::{Element, theme};

// Plain HTTP on purpose: the https endpoint serves an incomplete cert chain (the site uses http too).
const META_HOST: &str = "meta.metacast.eu";
const ICON_IDLE: &[u8] = include_bytes!("../res/radio-symbolic.svg");
const ICON_PLAYING: &[u8] = include_bytes!("../res/radio-playing-symbolic.svg");

pub struct Station {
    name: &'static str,
    slug: &'static str, // metacast now-playing id
    url: &'static str,
    logo: &'static [u8],
}

// The stations in radionova.bg's footer; streams and logos from each site's own player config.
const STATIONS: [Station; 9] = [
    Station { name: "Radio Nova", slug: "radionova", url: "http://play.global.audio/nova128?dist=WEBSITEBG", logo: include_bytes!("../res/logos/nova.svg") },
    Station { name: "Radio 1 Rock", slug: "radio1rock", url: "http://play.global.audio/radio1rock128?dist=WEBSITEBG", logo: include_bytes!("../res/logos/radio1rock.svg") },
    Station { name: "Radio 1", slug: "radio1", url: "http://play.global.audio/radio1128?dist=WEBSITEBG", logo: include_bytes!("../res/logos/radio1.svg") },
    Station { name: "BG Radio", slug: "bgradio", url: "http://play.global.audio/bgradio.ogg?dist=WEBSITEBG", logo: include_bytes!("../res/logos/bgradio.svg") },
    Station { name: "Radio Energy", slug: "radioenergy", url: "http://play.global.audio/nrj.ogg?dist=WEBSITEBG", logo: include_bytes!("../res/logos/nrj.svg") },
    Station { name: "Radio City", slug: "radiocity", url: "http://play.global.audio/city.ogg?dist=WEBSITEBG", logo: include_bytes!("../res/logos/city.svg") },
    Station { name: "Radio Veronika", slug: "radioveronika", url: "http://play.global.audio/veronika.ogg?dist=WEBSITEBG", logo: include_bytes!("../res/logos/veronika.svg") },
    Station { name: "Avto Radio", slug: "avtoradio", url: "https://playerservices.streamtheworld.com/api/livestream-redirect/AVTORADIOAAC_H.aac?dist=WEBSITEBG", logo: include_bytes!("../res/logos/avtoradio.svg") },
    Station { name: "Nova News", slug: "novanews", url: "https://playerservices.streamtheworld.com/api/livestream-redirect/RADIO_NOVANEWSAAC_H.aac?dist=WEBSITEBG", logo: include_bytes!("../res/logos/nova_news.svg") },
];
const CRIMSON: Color = Color::from_rgb(0xA8 as f32 / 255.0, 0x12 as f32 / 255.0, 0x3E as f32 / 255.0);
const PINK: Color = Color::from_rgb(0xD4 as f32 / 255.0, 0x3A as f32 / 255.0, 0x72 as f32 / 255.0);

fn main() -> cosmic::iced::Result {
    cosmic::applet::run::<Nova>(())
}

pub struct Nova {
    core: Core,
    popup: Option<Id>,
    player: Option<Child>, // set only in the instance that spawned the stream
    playing: bool,         // true if any instance's stream is running
    sink_input: Option<(u32, u64)>, // (player pid, pactl sink-input index)
    station: usize,
    volume: f32,
    artist: String,
    title: String,
    art_url: Option<String>,
    art: Option<widget::image::Handle>,
}

type Song = (String, String, Option<String>);

#[derive(Clone, Debug)]
pub enum Message {
    PopupClosed(Id),
    Surface(cosmic::surface::Action<Message>),
    Toggle,
    Volume(f32),
    Sync,
    Fetch,
    Station(usize),
    NowPlaying(usize, Option<Song>),
    Art(String, Option<Vec<u8>>),
    Quit,
}

impl Nova {
    /// Stops whatever is playing, in this instance or another one, then starts our stream.
    fn start(&mut self) {
        self.stop_all();
        // pulsesink maps playbin's linear volume to the stream volume; pactl % is cubic.
        let vol = (self.volume / 100.0).powi(3);
        let mut cmd = Command::new("gst-launch-1.0");
        cmd.args(["-q", "playbin", &format!("uri={}", STATIONS[self.station].url), &format!("volume={vol:.4}")])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        // Kill the player if the applet dies, so audio never outlives the panel.
        unsafe {
            cmd.pre_exec(|| {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                Ok(())
            });
        }
        match cmd.spawn() {
            Ok(child) => {
                write_config(PID_FILE, &child.id().to_string());
                self.player = Some(child);
                self.playing = true;
            }
            Err(e) => {
                self.artist = "Playback failed".into();
                self.title = format!("gst-launch-1.0: {e}");
            }
        }
    }

    /// Stops the shared stream, whichever instance owns it.
    fn stop_all(&mut self) {
        // Remove the pid file before killing, so the owner sees a deliberate stop, not a dropout.
        let pid = shared_pid();
        remove_config(PID_FILE);
        if let Some(pid) = pid {
            unsafe { libc::kill(pid as i32, libc::SIGTERM) };
        }
        if let Some(mut child) = self.player.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.playing = false;
        self.sink_input = None;
    }

    fn show_station(&mut self, i: usize) {
        self.station = i;
        self.artist = STATIONS[i].name.into();
        self.title.clear();
        self.art = None;
        self.art_url = None;
    }

    fn apply_volume(&mut self) {
        let Some(pid) = shared_pid() else { return };
        if self.sink_input.map(|(p, _)| p) != Some(pid) {
            self.sink_input = find_sink_input(pid).map(|idx| (pid, idx));
        }
        if let Some((_, idx)) = self.sink_input {
            let _ = Command::new("pactl")
                .args(["set-sink-input-volume", &idx.to_string(), &format!("{}%", self.volume.round())])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
}

impl Drop for Nova {
    fn drop(&mut self) {
        if self.player.is_some() {
            self.stop_all();
        }
    }
}

// The panel runs one applet process per monitor; they share one player through this pid file.
const PID_FILE: &str = "player.pid";

fn shared_pid() -> Option<u32> {
    let pid = read_config(PID_FILE)?.trim().parse().ok()?;
    // Guards against a stale file after a crash or reboot, and against pid reuse.
    let comm = std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
    (comm.trim() == "gst-launch-1.0").then_some(pid)
}

/// Kills this applet's copies on the other monitors (same executable, other pid).
fn kill_other_instances() {
    let Ok(me) = std::env::current_exe() else { return };
    let Ok(procs) = std::fs::read_dir("/proc") else { return };
    for p in procs.flatten() {
        let Some(pid) = p.file_name().to_str().and_then(|n| n.parse::<i32>().ok()) else { continue };
        if pid as u32 != std::process::id() && std::fs::read_link(p.path().join("exe")).ok().as_ref() == Some(&me) {
            unsafe { libc::kill(pid, libc::SIGTERM) };
        }
    }
}

fn config_file(name: &str) -> Option<std::path::PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|d| !d.is_empty())
        .map(Into::into)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")))?;
    Some(base.join("cosmo-bg-radios-player").join(name))
}

fn read_config(name: &str) -> Option<String> {
    std::fs::read_to_string(config_file(name)?).ok()
}

fn remove_config(name: &str) {
    if let Some(f) = config_file(name) {
        let _ = std::fs::remove_file(f);
    }
}

fn write_config(name: &str, value: &str) {
    let Some(f) = config_file(name) else { return };
    if let Some(dir) = f.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(f, value);
}

fn parse_volume(s: &str) -> Option<f32> {
    s.trim().parse::<f32>().ok().filter(|v| v.is_finite()).map(|v| v.clamp(0.0, 100.0))
}

// Saved by slug, not index, so reordering STATIONS keeps the user's choice.
fn parse_station(s: &str) -> Option<usize> {
    STATIONS.iter().position(|st| st.slug == s.trim())
}

fn find_sink_input(pid: u32) -> Option<u64> {
    let out = Command::new("pactl").args(["-f", "json", "list", "sink-inputs"]).output().ok()?;
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let pid = pid.to_string();
    v.as_array()?
        .iter()
        .find(|i| i["properties"]["application.process.id"].as_str() == Some(&pid))?["index"]
        .as_u64()
}

fn fetch_now_playing(slug: &str) -> Option<Song> {
    let addr = (META_HOST, 80).to_socket_addrs().ok()?.next()?;
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(4)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(4))).ok()?;
    write!(
        s,
        "GET /aim/?radio={slug} HTTP/1.0\r\nHost: {META_HOST}\r\nUser-Agent: cosmo-bg-radios-player\r\n\r\n"
    )
    .ok()?;
    let mut buf = Vec::new();
    s.read_to_end(&mut buf).ok()?;
    let resp = String::from_utf8_lossy(&buf);
    parse_now_playing(resp.split_once("\r\n\r\n")?.1)
}

fn parse_now_playing(body: &str) -> Option<Song> {
    let v: serde_json::Value = serde_json::from_str(body.trim_start_matches('\u{feff}')).ok()?;
    let now = v["nowplaying"].as_array()?.iter().find(|s| s["status"] == "playing")?;
    // Only http(s) URLs: the value goes on curl's command line.
    let art = now["imageUrl"]
        .as_str()
        .filter(|u| u.starts_with("https://") || u.starts_with("http://"))
        .map(String::from);
    Some((now["artist"].as_str()?.trim().into(), now["title"].as_str()?.trim().into(), art))
}

fn fetch_art(url: String) -> Task<Message> {
    cosmic::task::future(async move {
        let u = url.clone();
        let bytes = tokio::task::spawn_blocking(move || {
            // shortcut: curl subprocess instead of a TLS client crate; swap for ureq/reqwest if curl may be missing.
            let out = Command::new("curl")
                .args(["-sfL", "--max-time", "8", "--max-filesize", "5000000", &u])
                .output()
                .ok()?;
            (out.status.success() && !out.stdout.is_empty()).then_some(out.stdout)
        })
        .await
        .ok()
        .flatten();
        Message::Art(url, bytes)
    })
}

fn fetch(station: usize) -> Task<Message> {
    let slug = STATIONS[station].slug;
    cosmic::task::future(async move {
        let song = tokio::task::spawn_blocking(move || fetch_now_playing(slug)).await.ok().flatten();
        Message::NowPlaying(station, song)
    })
}

impl cosmic::Application for Nova {
    type Executor = cosmic::executor::Default;
    type Flags = ();
    type Message = Message;
    const APP_ID: &'static str = "io.github.CosmoBGRadiosPlayer";

    fn core(&self) -> &Core {
        &self.core
    }

    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    fn init(core: Core, _flags: ()) -> (Self, Task<Message>) {
        let station = read_config("station").and_then(|s| parse_station(&s)).unwrap_or(0);
        let app = Nova {
            core,
            popup: None,
            player: None,
            playing: shared_pid().is_some(),
            sink_input: None,
            station,
            volume: read_config("volume").and_then(|s| parse_volume(&s)).unwrap_or(70.0),
            artist: STATIONS[station].name.into(),
            title: String::new(),
            art_url: None,
            art: None,
        };
        (app, fetch(station))
    }

    fn on_close_requested(&self, id: Id) -> Option<Message> {
        Some(Message::PopupClosed(id))
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::PopupClosed(id) => {
                if self.popup == Some(id) {
                    self.popup = None;
                }
            }
            Message::Surface(a) => {
                return cosmic::task::batch([cosmic::task::message(cosmic::Action::Surface(a)), fetch(self.station)]);
            }
            Message::Toggle => {
                if self.playing {
                    self.stop_all();
                } else {
                    self.start();
                    return fetch(self.station);
                }
            }
            Message::Volume(v) => {
                self.volume = v;
                write_config("volume", &format!("{}", v.round())); // other monitors pick it up on Sync
                self.apply_volume();
            }
            Message::Sync => {
                // Our own stream ended: reconnect if it's still the shared one (a dropout),
                // otherwise another instance stopped or replaced it.
                if let Some(child) = self.player.as_mut() {
                    if !matches!(child.try_wait(), Ok(None)) {
                        let ours = read_config(PID_FILE).is_some_and(|p| p.trim() == child.id().to_string());
                        self.player = None;
                        if ours {
                            self.start();
                        }
                    }
                }
                let was_playing = self.playing;
                self.playing = shared_pid().is_some();
                if self.playing && self.sink_input.is_none() {
                    self.apply_volume(); // catches volume changes made while buffering
                }
                if let Some(v) = read_config("volume").and_then(|s| parse_volume(&s)) {
                    if (v - self.volume).abs() >= 0.5 {
                        self.volume = v;
                    }
                }
                if let Some(i) = read_config("station").and_then(|s| parse_station(&s)) {
                    if i != self.station {
                        self.show_station(i);
                        return fetch(i);
                    }
                }
                if self.playing && !was_playing {
                    return fetch(self.station);
                }
            }
            Message::Fetch => return fetch(self.station),
            Message::Station(i) if i != self.station && i < STATIONS.len() => {
                write_config("station", STATIONS[i].slug);
                self.show_station(i);
                if self.playing {
                    self.start();
                }
                return fetch(i);
            }
            Message::Station(_) => {}
            // Ignore late answers for a station the user already switched away from.
            Message::NowPlaying(i, Some((artist, title, art_url))) if i == self.station => {
                self.artist = artist;
                self.title = title;
                if art_url != self.art_url {
                    self.art = None;
                    self.art_url = art_url.clone();
                    if let Some(url) = art_url {
                        return fetch_art(url);
                    }
                }
            }
            Message::NowPlaying(..) => {}
            Message::Art(url, bytes) => {
                if self.art_url.as_ref() == Some(&url) {
                    self.art = bytes.map(widget::image::Handle::from_bytes);
                }
            }
            Message::Quit => {
                self.stop_all();
                kill_other_instances();
                std::process::exit(0);
            }
        }
        Task::none()
    }

    fn subscription(&self) -> Subscription<Message> {
        let sync = time::every(Duration::from_secs(1)).map(|_| Message::Sync);
        if !self.playing {
            return sync;
        }
        Subscription::batch([sync, time::every(Duration::from_secs(20)).map(|_| Message::Fetch)])
    }

    fn view(&self) -> Element<'_, Message> {
        let playing = self.playing;
        let have_popup = self.popup;
        let btn = self
            .core
            .applet
            .icon_button_from_handle({
                let mut h = icon::from_svg_bytes(if playing { ICON_PLAYING } else { ICON_IDLE });
                h.symbolic = true;
                h
            })
            .on_press_with_rectangle(move |offset, bounds| {
                if let Some(id) = have_popup {
                    return Message::Surface(destroy_popup(id));
                }
                Message::Surface(app_popup::<Nova>(
                    |_| Default::default(),
                    move |state: &mut Nova| {
                        let new_id = Id::unique();
                        state.popup = Some(new_id);
                        let mut s = state.core.applet.get_popup_settings(
                            state.core.main_window_id().unwrap(),
                            new_id,
                            None,
                            None,
                            None,
                        );
                        s.positioner.anchor_rect = Rectangle {
                            x: (bounds.x - offset.x) as i32,
                            y: (bounds.y - offset.y) as i32,
                            width: bounds.width as i32,
                            height: bounds.height as i32,
                        };
                        s
                    },
                    Some(Box::new(|state: &Nova| {
                        Element::from(state.core.applet.popup_container(popup_view(state)))
                            .map(cosmic::Action::App)
                    })),
                ))
            });

        let name = STATIONS[self.station].name;
        let tip = if playing { format!("{name} · {} – {}", self.artist, self.title) } else { name.into() };
        self.core
            .applet
            .applet_tooltip::<Message>(btn, tip, self.popup.is_some(), Message::Surface, None)
            .into()
    }

    fn view_window(&self, _id: Id) -> Element<'_, Message> {
        widget::text("").into()
    }

    fn style(&self) -> Option<cosmic::iced::theme::Style> {
        Some(cosmic::applet::style())
    }
}

const END1: Ellipsize = Ellipsize::End(EllipsizeHeightLimit::Lines(1));
const END2: Ellipsize = Ellipsize::End(EllipsizeHeightLimit::Lines(2));

fn brand_button(radius: f32) -> theme::Button {
    let style = move |bg: Color| {
        let mut s = button::Style::new();
        s.background = Some(Background::Color(bg));
        s.border_radius = radius.into();
        s.icon_color = Some(Color::WHITE);
        s.text_color = Some(Color::WHITE);
        s
    };
    theme::Button::Custom {
        active: Box::new(move |_, _| style(CRIMSON)),
        disabled: Box::new(move |_| style(CRIMSON)),
        hovered: Box::new(move |_, _| style(PINK)),
        pressed: Box::new(move |_, _| style(PINK)),
    }
}

fn popup_view(state: &Nova) -> Element<'_, Message> {
    let playing = state.playing;

    let badge: Element<'_, Message> = if playing {
        widget::container(text::caption_heading("●  LIVE"))
            .padding([3, 10])
            .class(theme::Container::custom(|_| widget::container::Style {
                background: Some(Background::Color(CRIMSON)),
                text_color: Some(Color::WHITE),
                border: Border { radius: 12.0.into(), ..Default::default() },
                ..Default::default()
            }))
            .into()
    } else {
        text::caption("OFF AIR").into()
    };

    let names: Vec<&'static str> = STATIONS.iter().map(|s| s.name).collect();
    let header = widget::Row::new()
        .push(
            widget::dropdown::popup_dropdown(
                names,
                Some(state.station),
                Message::Station,
                state.popup.unwrap_or(Id::NONE),
                Message::Surface,
                |m| m,
            )
            .icons(std::borrow::Cow::Owned(STATIONS.iter().map(|s| icon::from_svg_bytes(s.logo)).collect()))
            .width(Length::Fill),
        )
        .push(badge)
        .spacing(12)
        .align_y(Alignment::Center);

    // Album art from the station's metadata, falling back to the station's logo.
    let art: Element<'_, Message> = match &state.art {
        Some(h) => widget::image(h.clone())
            .width(72)
            .height(72)
            .content_fit(ContentFit::Cover)
            .border_radius(12.0)
            .into(),
        None => widget::icon(icon::from_svg_bytes(STATIONS[state.station].logo)).size(72).into(),
    };

    let now = widget::Column::new()
        .push(text::caption(if playing { "NOW PLAYING" } else { "ON AIR NOW" }).class(theme::Text::Accent))
        .push(text::heading(state.artist.as_str()).ellipsize(END1))
        .push(text::body(state.title.as_str()).ellipsize(END2))
        .spacing(2)
        .width(Length::Fill);

    let play = button::custom(
        icon::from_name(if playing { "media-playback-stop-symbolic" } else { "media-playback-start-symbolic" })
            .size(24)
            .icon(),
    )
    .padding(14)
    .class(brand_button(26.0))
    .on_press(Message::Toggle);

    let vol_icon = match state.volume {
        v if v <= 0.0 => "audio-volume-muted-symbolic",
        v if v < 34.0 => "audio-volume-low-symbolic",
        v if v < 67.0 => "audio-volume-medium-symbolic",
        _ => "audio-volume-high-symbolic",
    };
    let volume = widget::Row::new()
        .push(icon::from_name(vol_icon).size(16).icon())
        .push(widget::slider(0.0..=100.0, state.volume, Message::Volume))
        .push(text::caption(format!("{:>3.0}%", state.volume)))
        .spacing(12)
        .align_y(Alignment::Center);

    let footer = widget::Row::new()
        .push(widget::space::horizontal())
        .push(
            button::text("Quit")
                .leading_icon(icon::from_name("application-exit-symbolic"))
                .on_press(Message::Quit),
        );

    widget::Column::new()
        .push(header)
        .push(widget::divider::horizontal::default())
        .push(
            widget::Row::new()
                .push(art)
                .push(now)
                .push(play)
                .spacing(14)
                .align_y(Alignment::Center),
        )
        .push(volume)
        .push(widget::divider::horizontal::default())
        .push(footer)
        .spacing(14)
        .padding([16, 20])
        .width(Length::Fixed(360.0))
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_current_song() {
        let body = "\u{feff}{\"nowplaying\":[{\"artist\":\"York \",\"title\":\"On The Beach\",\"status\":\"playing\"},{\"artist\":\"X\",\"title\":\"Y\",\"status\":\"history\"}]}";
        assert_eq!(parse_now_playing(body), Some(("York".into(), "On The Beach".into(), None)));
        let with_art = "{\"nowplaying\":[{\"artist\":\"A\",\"title\":\"T\",\"status\":\"playing\",\"imageUrl\":\"https://x/a.jpg\"}]}";
        assert_eq!(parse_now_playing(with_art).unwrap().2.as_deref(), Some("https://x/a.jpg"));
        let bad_art = "{\"nowplaying\":[{\"artist\":\"A\",\"title\":\"T\",\"status\":\"playing\",\"imageUrl\":\"-o/tmp/x\"}]}";
        assert_eq!(parse_now_playing(bad_art).unwrap().2, None);
        assert_eq!(parse_now_playing("{\"nowplaying\":[]}"), None);
        assert_eq!(parse_now_playing("<html>"), None);
    }

    #[test]
    fn parses_saved_volume() {
        assert_eq!(parse_volume("42\n"), Some(42.0));
        assert_eq!(parse_volume("250"), Some(100.0));
        assert_eq!(parse_volume("NaN"), None);
        assert_eq!(parse_volume(""), None);
    }

    #[test]
    fn parses_saved_station() {
        assert_eq!(parse_station("radionova\n"), Some(0));
        assert_eq!(parse_station("novanews"), Some(8));
        assert_eq!(parse_station("gone"), None);
        assert_eq!(parse_station(""), None);
    }
}
