//! The command line twin of the GUI: the same node, the same groups, no window.
//!
//! Every command runs against a [`Core`]. `flipflop` starts its own node with the identity in
//! `--dir` and exits when the job is done; if the GUI already has that directory open it sends the
//! command there instead (see [`crate::ipc`]) and the GUI runs it, printing back through [`Out`].

use std::{
    io::Write,
    path::PathBuf,
    sync::Mutex,
    time::{Duration, Instant},
};

use crate::{
    core::{Core, GroupInfo, GroupView, GroupsView, MemberState, Peer},
    format,
};
use anyhow::{Context, Result, anyhow, bail};
use clap::{Parser, Subcommand};
use iroh::EndpointId;
use serde_json::{Value, json};
use tokio::time::sleep;

macro_rules! say {
    ($cx:expr, $($t:tt)*) => { $cx.line(&format!($($t)*)) };
}

#[derive(Parser)]
#[command(
    name = "flipflop",
    about = "flipflop from the command line: groups with files, texts and a scratchpad"
)]
pub struct Cli {
    /// Where this node keeps its identity and groups.
    #[arg(long, env = "FLIPFLOP_DIR", global = true)]
    pub dir: Option<PathBuf>,
    /// Where downloaded files go (default: Downloads/flipflop).
    #[arg(long, env = "FLIPFLOP_DOWNLOADS", global = true)]
    pub downloads: Option<PathBuf>,
    /// How long (seconds) to wait for peers and for changes to sync.
    #[arg(long, default_value_t = 8, global = true)]
    pub wait: u64,
    /// Print JSON, for `id`, `peers`, `group list`, `text list` and `text send`.
    #[arg(long, global = true)]
    pub json: bool,
    /// Only ask a flipflop that is already running: exits with status 3 if there is none.
    #[arg(long, global = true)]
    pub no_start: bool,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    /// Print this node's id, name and ticket.
    Id,
    /// Show or change this device's name.
    Name { new: Option<String> },
    /// List peers: nearby ones and saved contacts.
    Peers,
    /// Connect to a peer by ticket (or endpoint id) and save it as a contact.
    Connect { ticket: String },
    /// Give a contact a local name (empty to remove it).
    Rename { peer: String, alias: String },
    /// Remove a contact.
    Forget { peer: String },
    /// Pair with a peer: you get a private implied group (see `peers`), and what you put in it reaches them once they pair back.
    Pair { peer: String },
    /// Stop pairing with a peer; the implied group goes away.
    Unpair { peer: String },
    /// What is new in each group since you last looked.
    Home {
        /// Mark everything as seen afterwards.
        #[arg(long)]
        seen: bool,
    },
    /// Groups: create, invite, accept, settings.
    #[command(subcommand)]
    Group(GroupCmd),
    /// Guest links: groups that anyone with a link joins from a browser. Needs `serve` (or the app) to be running.
    #[command(subcommand)]
    Guest(GuestCmd),
    /// Files offered to a group.
    #[command(subcommand)]
    File(FileCmd),
    /// Texts (links, codes, anything) shared in a group.
    #[command(subcommand)]
    Text(TextCmd),
    /// The group's scratchpad.
    #[command(subcommand)]
    Pad(PadCmd),
    /// WebAssembly apps (not implemented yet).
    Apps,
    /// Open the desktop app (`flipflop-gui`) on the same --dir.
    #[command(alias = "open")]
    Gui,
    /// Keep running: sync, download, serve files, print events. Stops after --secs, or on Ctrl-C.
    Serve {
        #[arg(long)]
        secs: Option<u64>,
    },
}

#[derive(Subcommand)]
pub enum GroupCmd {
    /// List groups and pending invitations.
    List,
    /// Create a group.
    New,
    /// Members, settings and counts of one group.
    Show { group: String },
    /// Name the group, for everybody (empty to remove it).
    Rename { group: String, name: String },
    /// Leave (delete locally) a group.
    Leave { group: String },
    /// Invite a contact.
    Invite { group: String, peer: String },
    /// Accept an invitation (group id, haiku or inviter name).
    Accept { invite: String },
    /// Decline an invitation.
    Decline { invite: String },
    /// Per-group settings on this device.
    Settings {
        group: String,
        /// Download every offered file automatically.
        #[arg(long)]
        auto_download: Option<bool>,
        /// Stop sharing a file once everybody has downloaded it.
        #[arg(long)]
        auto_stop: Option<bool>,
        /// Serve the files you download to the rest of the group too.
        #[arg(long)]
        auto_rehost: Option<bool>,
    },
}

#[derive(Subcommand)]
pub enum GuestCmd {
    /// List guest links.
    List,
    /// Make a guest link: prints the address for browsers on this network and the one for anywhere.
    New {
        /// Let guests upload files.
        #[arg(long)]
        uploads: bool,
        /// A name for the group.
        #[arg(long)]
        name: Option<String>,
    },
    /// Turn an existing group into a guest group: prints its new addresses.
    Enable {
        group: String,
        /// Let guests upload files.
        #[arg(long)]
        uploads: bool,
    },
    /// Print the addresses of a guest link.
    Show { group: String },
    /// Allow or forbid uploads on a guest link.
    Uploads {
        group: String,
        #[arg(action = clap::ArgAction::Set)]
        on: bool,
    },
    /// Close a guest link: guests are disconnected and the group is deleted.
    Close { group: String },
}

#[derive(Subcommand)]
pub enum FileCmd {
    List {
        group: String,
    },
    /// Offer a file; stays online until everyone has it or --wait runs out.
    Offer {
        group: String,
        path: PathBuf,
        /// "file", "media" or "apk".
        #[arg(long, default_value = "file")]
        kind: String,
        /// Name to show instead of the file's own.
        #[arg(long)]
        name: Option<String>,
    },
    /// Stop sharing one of your files.
    Stop {
        group: String,
        file: String,
    },
    /// Download a file now, also if it was on hold.
    Get {
        group: String,
        file: String,
    },
    /// Call off a file's download and don't fetch it automatically; `get` takes it off hold.
    Hold {
        group: String,
        file: String,
    },
}

#[derive(Subcommand)]
pub enum TextCmd {
    /// Every group's without GROUP.
    List {
        group: Option<String>,
        /// Leave them as not seen.
        #[arg(long)]
        peek: bool,
    },
    Send {
        group: String,
        text: String,
    },
    Delete {
        group: String,
        id: String,
    },
}

#[derive(Subcommand)]
pub enum PadCmd {
    Show {
        group: String,
    },
    /// Replace the scratchpad's text.
    Set {
        group: String,
        text: String,
    },
    /// Add a line at the end.
    Append {
        group: String,
        text: String,
    },
}

/// Where a command writes what it prints: stdout, or the socket of a CLI that routed it here.
pub struct Out(Mutex<Box<dyn Write + Send>>);

impl Out {
    pub fn new(w: impl Write + Send + 'static) -> Out {
        Out(Mutex::new(Box::new(w)))
    }

    pub fn stdout() -> Out {
        Out::new(std::io::stdout())
    }

    fn line(&self, s: &str) {
        let mut w = self.0.lock().unwrap();
        let _ = writeln!(w, "{s}");
        let _ = w.flush();
    }
}

/// What a running command needs besides the node.
pub struct Ctx {
    pub out: Out,
    /// Relative paths in arguments are relative to this (the directory the CLI was started in).
    pub cwd: PathBuf,
    /// Running inside the GUI on behalf of a CLI process.
    pub routed: bool,
}

impl Ctx {
    fn line(&self, s: &str) {
        self.out.line(s);
    }
}

impl Cli {
    fn has_json(&self) -> bool {
        matches!(
            self.command,
            Command::Id
                | Command::Peers
                | Command::Group(GroupCmd::List)
                | Command::Text(TextCmd::List { .. } | TextCmd::Send { .. })
        )
    }
}

pub async fn run(core: &Core, cx: &Ctx, cli: &Cli) -> Result<()> {
    let wait = Duration::from_secs(cli.wait);
    if cli.json && !cli.has_json() {
        bail!("this command has no --json output");
    }
    match &cli.command {
        Command::Id => {
            wait_for(wait, || !core.ticket().is_empty()).await;
            if cli.json {
                say!(
                    cx,
                    "{}",
                    json!({
                        "id": core.id().to_string(),
                        "name": core.name(),
                        "ticket": core.ticket(),
                    })
                );
                return Ok(());
            }
            say!(cx, "id      {}", core.id());
            say!(cx, "name    {}", core.name());
            say!(cx, "ticket  {}", core.ticket());
        }
        Command::Name { new } => {
            if let Some(new) = new {
                core.set_name(new);
            }
            say!(cx, "{}", core.name());
        }
        Command::Peers => {
            sleep(wait.min(Duration::from_secs(4))).await;
            if cli.json {
                let peers: Vec<Value> = core.peers().iter().map(peer_json).collect();
                say!(cx, "{}", json!({ "peers": peers }));
                return Ok(());
            }
            for p in core.peers() {
                say!(cx, "{}", peer_line(&p));
            }
        }
        Command::Connect { ticket } => {
            let id = match ticket.parse::<EndpointId>() {
                Ok(id) => {
                    core.connect(id).await?;
                    id
                }
                Err(_) => core.connect_ticket(ticket).await?,
            };
            say!(cx, "connected to {}", id.fmt_short());
            sleep(Duration::from_secs(1)).await;
        }
        Command::Rename { peer, alias } => {
            let id = resolve_peer(core, peer, wait).await?;
            core.rename_contact(id, alias);
        }
        Command::Forget { peer } => {
            let id = resolve_peer(core, peer, wait).await?;
            core.forget_contact(id);
        }
        Command::Pair { peer } => {
            let id = resolve_peer(core, peer, wait).await?;
            core.pair(id);
            sleep(Duration::from_secs(2)).await;
            say!(cx, "{}", pair_status(core, id));
        }
        Command::Unpair { peer } => {
            let id = resolve_peer(core, peer, wait).await?;
            core.unpair(id);
            sleep(Duration::from_secs(1)).await;
            say!(cx, "{}", pair_status(core, id));
        }
        Command::Home { seen } => {
            sleep(wait.min(Duration::from_secs(2))).await;
            let invites = core.groups().invites;
            let news = core.unseen();
            let moving = core.transfers_now();
            for t in &moving.items {
                let action = if t.queued {
                    "queued"
                } else {
                    match t.kind.as_str() {
                        "upload" => "uploading",
                        "receive" => "receiving",
                        "prepare" => "preparing",
                        _ => "downloading",
                    }
                };
                let bytes = match t.total {
                    Some(total) if total > 0 => {
                        format!("  {} of {}", format::size(t.done), format::size(total))
                    }
                    _ if t.done > 0 => format!("  {}", format::size(t.done)),
                    _ => String::new(),
                };
                let peer = if t.peer.is_empty() {
                    String::new()
                } else if t.kind == "upload" {
                    format!(" to {}", t.peer)
                } else {
                    format!(" from {}", t.peer)
                };
                say!(
                    cx,
                    "transfer  {}  {action} {}{peer}{bytes}",
                    &t.group[..t.group.len().min(8)],
                    t.name
                );
            }
            for i in &invites {
                say!(
                    cx,
                    "invite  {}  from {}  (flipflop group accept {})",
                    i.haiku,
                    i.inviter_name,
                    &i.group[..8]
                );
            }
            for n in &news {
                say!(
                    cx,
                    "{}  {}{}",
                    &n.group[..8],
                    n.title,
                    if n.with.is_some() { "  (paired)" } else { "" }
                );
                for line in n.lines() {
                    say!(cx, "    {line}");
                }
            }
            if invites.is_empty() && news.is_empty() && moving.items.is_empty() {
                say!(cx, "all caught up");
            }
            if *seen {
                core.mark_all_seen();
            }
        }
        Command::Group(cmd) => group(core, cx, cmd, wait, cli.json).await?,
        Command::Guest(cmd) => guest(core, cx, cmd, wait).await?,
        Command::File(cmd) => file(core, cx, cmd, wait).await?,
        Command::Text(cmd) => text(core, cx, cmd, wait, cli.json).await?,
        Command::Pad(cmd) => pad(core, cx, cmd, wait).await?,
        Command::Apps => say!(
            cx,
            "Apps are not implemented yet: groups will share WebAssembly apps with a hypereffect.dev interface."
        ),
        // The binary launches the app itself; this only runs when it was already open.
        Command::Gui => say!(cx, "the app is already open"),
        Command::Serve { .. } if cx.routed => {
            say!(
                cx,
                "the running app is already serving as {} ({})",
                core.name(),
                core.id()
            );
        }
        Command::Serve { secs } => {
            say!(cx, "serving as {} ({})", core.name(), core.id());
            wait_for(Duration::from_secs(10), || !core.ticket().is_empty()).await;
            say!(cx, "ticket {}", core.ticket());
            match secs {
                Some(s) => sleep(Duration::from_secs(*s)).await,
                None => {
                    let _ = tokio::signal::ctrl_c().await;
                }
            }
        }
    }
    Ok(())
}

// ---- guest links ----------------------------------------------------------------------

fn guest_group(core: &Core, query: &str) -> Result<(GroupInfo, crate::core::GuestInfo)> {
    let info = find_group(core, query)?;
    let guest = info
        .guest
        .clone()
        .ok_or_else(|| anyhow!("{query:?} is not a guest group"))?;
    Ok((info, guest))
}

async fn show_guest(core: &Core, cx: &Ctx, id: &str, wait: Duration) -> Result<()> {
    wait_for(wait, || {
        core.groups().groups.iter().any(|g| {
            g.id == id
                && g.guest
                    .as_ref()
                    .is_some_and(|l| l.lan_url.is_some() && l.web_url.is_some())
        })
    })
    .await;
    let (info, guest) = guest_group(core, id)?;
    say!(
        cx,
        "{}  {}  uploads {}",
        &info.id[..8],
        title(&info),
        if guest.uploads { "on" } else { "off" }
    );
    say!(
        cx,
        "  same network  {}",
        guest.lan_url.as_deref().unwrap_or("(not available)")
    );
    say!(
        cx,
        "  anywhere      {}",
        guest
            .web_url
            .as_deref()
            .unwrap_or("(not available yet: no home relay)")
    );
    for g in &guest.guests {
        say!(cx, "  {}{}", g.name, if g.online { "  online" } else { "" });
    }
    Ok(())
}

async fn guest(core: &Core, cx: &Ctx, cmd: &GuestCmd, wait: Duration) -> Result<()> {
    match cmd {
        GuestCmd::List => {
            let ids: Vec<String> = core
                .groups()
                .groups
                .iter()
                .filter(|g| g.guest.is_some())
                .map(|g| g.id.clone())
                .collect();
            for id in &ids {
                show_guest(core, cx, id, Duration::ZERO).await?;
            }
            if ids.is_empty() {
                say!(cx, "no guest links");
            }
        }
        GuestCmd::New { uploads, name } => {
            let id = core.create_guest_link(*uploads);
            if let Some(name) = name {
                core.rename_group(&id, name);
            }
            show_guest(core, cx, &id, wait).await?;
        }
        GuestCmd::Enable { group, uploads } => {
            let info = find_group(core, group)?;
            if !core.enable_guest_link(&info.id, *uploads) {
                bail!("{group} is an implied group or already has a guest link");
            }
            show_guest(core, cx, &info.id, wait).await?;
        }
        GuestCmd::Show { group } => {
            let (info, _) = guest_group(core, group)?;
            show_guest(core, cx, &info.id, wait).await?;
        }
        GuestCmd::Uploads { group, on } => {
            let (info, _) = guest_group(core, group)?;
            core.set_guest_uploads(&info.id, *on);
        }
        GuestCmd::Close { group } => {
            let (info, _) = guest_group(core, group)?;
            core.close_guest_link(&info.id);
        }
    }
    Ok(())
}

// ---- groups ---------------------------------------------------------------------------

async fn group(core: &Core, cx: &Ctx, cmd: &GroupCmd, wait: Duration, json: bool) -> Result<()> {
    match cmd {
        GroupCmd::List => {
            // Invites that were waiting for us arrive when the inviter connects.
            sleep(wait.min(Duration::from_secs(4))).await;
            let view = core.groups();
            if json {
                say!(cx, "{}", groups_json(core, &view));
                return Ok(());
            }
            for g in view.groups.iter().filter(|g| g.with.is_none()) {
                say!(cx, "{}  {}  {}", &g.id[..8], title(g), summary(g));
            }
            for i in &view.invites {
                say!(
                    cx,
                    "invite  {}  from {}  (flipflop group accept {})",
                    i.haiku,
                    i.inviter_name,
                    &i.group[..8]
                );
            }
            if view.groups.iter().all(|g| g.with.is_some()) && view.invites.is_empty() {
                say!(cx, "no groups");
            }
        }
        GroupCmd::New => {
            let id = core.create_group();
            let info = find_group(core, &id)?;
            say!(cx, "{}  {}", id, info.haiku);
        }
        GroupCmd::Show { group } => {
            let info = find_group(core, group)?;
            settle(core, &info.id, wait).await;
            let v = core.group_view(&info.id).context("group vanished")?;
            core.mark_seen(&info.id);
            say!(cx, "{}", title(&info));
            say!(cx, "id            {}", info.id);
            say!(cx, "haiku         {}", info.haiku);
            say!(cx, "auto-download {}", info.auto_download);
            say!(cx, "auto-stop     {}", info.auto_stop);
            say!(cx, "auto-rehost   {}", info.auto_rehost);
            say!(cx, "members:");
            for m in &v.members {
                say!(
                    cx,
                    "  {}  {}{}",
                    m.id.chars().take(8).collect::<String>(),
                    m.name,
                    if m.me {
                        "  (this device)"
                    } else if m.online {
                        "  online"
                    } else {
                        ""
                    }
                );
            }
            for m in info.members.iter().filter(|m| {
                m.state != MemberState::Accepted
                    && !v.members.iter().any(|d| d.id == m.id.to_string())
            }) {
                say!(cx, "  {}  {}  {:?}", m.id.fmt_short(), m.name, m.state);
            }
            say!(
                cx,
                "{} files, {} texts, scratchpad {} chars",
                v.files.len(),
                v.texts.len(),
                v.scratch.chars().count()
            );
        }
        GroupCmd::Rename { group, name } => {
            let info = find_group(core, group)?;
            core.rename_group(&info.id, name);
        }
        GroupCmd::Leave { group } => {
            let info = find_group(core, group)?;
            core.delete_group(&info.id);
        }
        GroupCmd::Invite { group, peer } => {
            let info = find_group(core, group)?;
            let id = resolve_peer(core, peer, wait).await?;
            core.add_to_group(&info.id, id);
            wait_for(wait, || {
                core.groups()
                    .groups
                    .iter()
                    .find(|g| g.id == info.id)
                    .is_some_and(|g| {
                        g.members
                            .iter()
                            .any(|m| m.id == id && m.state != MemberState::Pending)
                    })
            })
            .await;
            let state = core
                .groups()
                .groups
                .iter()
                .find(|g| g.id == info.id)
                .and_then(|g| g.members.iter().find(|m| m.id == id).map(|m| m.state));
            say!(cx, "invitation {:?}", state.unwrap_or(MemberState::Pending));
            // Stay a moment: an answer may come right back.
            wait_for(wait, || {
                core.groups()
                    .groups
                    .iter()
                    .find(|g| g.id == info.id)
                    .is_some_and(|g| {
                        g.members.iter().any(|m| {
                            m.id == id
                                && matches!(m.state, MemberState::Accepted | MemberState::Declined)
                        })
                    })
            })
            .await;
            let state = core
                .groups()
                .groups
                .iter()
                .find(|g| g.id == info.id)
                .and_then(|g| g.members.iter().find(|m| m.id == id).map(|m| m.state));
            say!(
                cx,
                "{} is now {:?}",
                peer,
                state.unwrap_or(MemberState::Pending)
            );
        }
        GroupCmd::Accept { invite } | GroupCmd::Decline { invite } => {
            let accept = matches!(cmd, GroupCmd::Accept { .. });
            wait_for(wait, || find_invite(core, invite).is_ok()).await;
            let (inviter, gid) = find_invite(core, invite)?;
            if accept {
                core.accept_invite(inviter, &gid);
            } else {
                core.reject_invite(inviter, &gid);
            }
            // Let the answer (and the documents, on accept) go out and come back.
            sleep(Duration::from_secs(if accept { 4 } else { 2 })).await;
            say!(cx, "{}", if accept { "accepted" } else { "declined" });
        }
        GroupCmd::Settings {
            group,
            auto_download,
            auto_stop,
            auto_rehost,
        } => {
            let info = find_group(core, group)?;
            core.set_group_settings(&info.id, *auto_download, *auto_stop, *auto_rehost);
            let info = find_group(core, &info.id)?;
            say!(cx, "auto-download {}", info.auto_download);
            say!(cx, "auto-stop     {}", info.auto_stop);
            say!(cx, "auto-rehost   {}", info.auto_rehost);
        }
    }
    Ok(())
}

// ---- files ----------------------------------------------------------------------------

async fn file(core: &Core, cx: &Ctx, cmd: &FileCmd, wait: Duration) -> Result<()> {
    match cmd {
        FileCmd::List { group } => {
            let gid = find_group(core, group)?.id;
            settle(core, &gid, wait).await;
            let v = core.group_view(&gid).context("group vanished")?;
            core.mark_seen(&gid);
            if v.files.is_empty() {
                say!(cx, "no files");
            }
            for f in &v.files {
                say!(cx, "{}", file_line(f));
            }
        }
        FileCmd::Offer {
            group,
            path,
            kind,
            name,
        } => {
            let gid = find_group(core, group)?.id;
            settle(core, &gid, wait.min(Duration::from_secs(6))).await;
            let path = cx.cwd.join(path);
            let path = std::fs::canonicalize(&path)
                .with_context(|| format!("no such file: {}", path.display()))?;
            let fid = core
                .offer_file(&gid, path, name.clone(), kind, false)
                .await?;
            say!(cx, "offered {fid}");
            // Serve until everybody else has it (or the timeout), so the transfer can happen.
            let started = Instant::now();
            loop {
                let v = core.group_view(&gid).context("group vanished")?;
                let f = v
                    .files
                    .iter()
                    .find(|f| f.id == fid)
                    .context("offer vanished")?;
                if f.stopped || (f.audience > 0 && f.downloaded_by.len() >= f.audience) {
                    say!(cx, "{}", file_line(f));
                    break;
                }
                if started.elapsed() > wait {
                    say!(cx, "{}", file_line(f));
                    say!(
                        cx,
                        "(still on offer: keep a node running with `serve` so members can download it)"
                    );
                    break;
                }
                sleep(Duration::from_millis(300)).await;
            }
        }
        FileCmd::Stop { group, file } => {
            let gid = find_group(core, group)?.id;
            let fid = find_file(core, &gid, file)?;
            core.stop_file(&gid, &fid)?;
            sleep(Duration::from_secs(3)).await;
            say!(cx, "stopped");
        }
        FileCmd::Get { group, file } => {
            let gid = find_group(core, group)?.id;
            settle(core, &gid, wait).await;
            let fid = find_file(core, &gid, file)?;
            let path = core.download_file(&gid, &fid).await?;
            say!(cx, "saved to {}", path.display());
            sleep(Duration::from_secs(2)).await;
        }
        FileCmd::Hold { group, file } => {
            let gid = find_group(core, group)?.id;
            let fid = find_file(core, &gid, file)?;
            core.hold_file(&gid, &fid)?;
            say!(cx, "on hold");
        }
    }
    Ok(())
}

// ---- texts and scratchpad -------------------------------------------------------------

async fn text(core: &Core, cx: &Ctx, cmd: &TextCmd, wait: Duration, json: bool) -> Result<()> {
    match cmd {
        TextCmd::List { group, peek } => {
            let groups = match group {
                Some(group) => vec![find_group(core, group)?],
                None => core.groups().groups,
            };
            if let [info] = groups.as_slice() {
                settle(core, &info.id, wait).await;
            } else {
                sleep(wait.min(Duration::from_secs(4))).await;
            }
            let me = core.me_id();
            let mut found = Vec::new();
            let mut empty = true;
            for info in &groups {
                let texts = core
                    .with_group_doc(&info.id, |d| d.texts())
                    .context("group vanished")?;
                empty &= texts.is_empty();
                if !peek {
                    core.mark_seen(&info.id);
                }
                if json {
                    found.extend(texts.iter().map(|t| {
                        json!({
                            "id": t.id,
                            "group": info.id,
                            "from": t.from,
                            "name": t.name,
                            "text": t.text,
                            "ts": t.ts,
                            "mine": t.from == me,
                        })
                    }));
                    continue;
                }
                if group.is_none() && !texts.is_empty() {
                    say!(cx, "{}  {}", &info.id[..8], title(info));
                }
                for t in &texts {
                    say!(
                        cx,
                        "{}  {}  {}{}",
                        &t.id[..t.id.len().min(13)],
                        format::time(t.ts),
                        t.name,
                        if t.from == me { " (you)" } else { "" }
                    );
                    for line in t.text.lines() {
                        say!(cx, "    {line}");
                    }
                }
            }
            if json {
                say!(cx, "{}", json!({ "texts": found }));
            } else if empty {
                say!(cx, "no texts");
            }
        }
        TextCmd::Send { group, text } => {
            let gid = find_group(core, group)?.id;
            settle(core, &gid, wait.min(Duration::from_secs(5))).await;
            core.send_text(&gid, text)?;
            if !cx.routed {
                sleep(Duration::from_secs(3)).await;
            }
            let waiting = find_group(core, &gid)?.waiting();
            if json {
                say!(cx, "{}", json!({ "group": gid, "queued": waiting }));
                return Ok(());
            }
            say!(
                cx,
                "{}",
                if waiting {
                    "queued until they pair back"
                } else {
                    "sent"
                }
            );
        }
        TextCmd::Delete { group, id } => {
            let gid = find_group(core, group)?.id;
            settle(core, &gid, wait.min(Duration::from_secs(5))).await;
            let v = core.group_view(&gid).context("group vanished")?;
            let hits: Vec<_> = v
                .texts
                .iter()
                .filter(|t| t.id.starts_with(id.as_str()))
                .collect();
            let [t] = hits.as_slice() else {
                bail!("{} snippets match {id:?}", hits.len())
            };
            core.delete_text(&gid, &t.id.clone())?;
            sleep(Duration::from_secs(3)).await;
            say!(cx, "deleted");
        }
    }
    Ok(())
}

async fn pad(core: &Core, cx: &Ctx, cmd: &PadCmd, wait: Duration) -> Result<()> {
    match cmd {
        PadCmd::Show { group } => {
            let gid = find_group(core, group)?.id;
            settle(core, &gid, wait).await;
            core.mark_seen(&gid);
            say!(cx, "{}", core.scratch(&gid).unwrap_or_default());
        }
        PadCmd::Set { group, text } => {
            let gid = find_group(core, group)?.id;
            settle(core, &gid, wait.min(Duration::from_secs(5))).await;
            core.set_scratch(&gid, text);
            sleep(Duration::from_secs(3)).await;
        }
        PadCmd::Append { group, text } => {
            let gid = find_group(core, group)?.id;
            settle(core, &gid, wait.min(Duration::from_secs(5))).await;
            let mut current = core.scratch(&gid).unwrap_or_default();
            if !current.is_empty() && !current.ends_with('\n') {
                current.push('\n');
            }
            current.push_str(text);
            current.push('\n');
            core.set_scratch(&gid, &current);
            sleep(Duration::from_secs(3)).await;
        }
    }
    Ok(())
}

// ---- helpers --------------------------------------------------------------------------

async fn wait_for(limit: Duration, mut done: impl FnMut() -> bool) -> bool {
    let started = Instant::now();
    while !done() {
        if started.elapsed() > limit {
            return false;
        }
        sleep(Duration::from_millis(200)).await;
    }
    true
}

/// Wait until some other member of the group is connected, then give the sync a moment.
async fn settle(core: &Core, gid: &str, limit: Duration) {
    if limit.is_zero() {
        return;
    }
    let others_online = || {
        core.group_view(gid)
            .is_some_and(|v| v.members.iter().any(|m| !m.me && m.online))
    };
    if wait_for(limit, others_online).await {
        sleep(Duration::from_millis(2500)).await;
    }
}

fn title(g: &GroupInfo) -> String {
    match g.with.and_then(|w| g.members.iter().find(|m| m.id == w)) {
        Some(m) if g.waiting() => format!("{} (waiting for them to pair)", m.name),
        Some(m) => format!("{} (paired)", m.name),
        None => g.name.clone().unwrap_or_else(|| g.haiku.clone()),
    }
}

fn summary(g: &GroupInfo) -> String {
    let n = |s: MemberState| g.members.iter().filter(|m| m.state == s).count();
    format!(
        "{} joined, {} invited, {} declined",
        n(MemberState::Accepted),
        n(MemberState::Sent) + n(MemberState::Pending),
        n(MemberState::Declined)
    )
}

fn peer_line(p: &Peer) -> String {
    let mut tags = vec![];
    if p.connected {
        tags.push("connected");
    }
    if p.saved {
        tags.push("saved");
    }
    if p.lan {
        tags.push("lan");
    }
    if p.ble {
        tags.push("ble");
    }
    if p.mutual() {
        tags.push("paired");
    } else if p.paired {
        tags.push("pairing: waiting for them");
    } else if p.paired_us {
        tags.push("wants to pair");
    }
    let name = match &p.alias {
        Some(a) => format!("{a} ({})", p.name),
        None => p.name.clone(),
    };
    let group = p
        .pair_group
        .as_ref()
        .map(|g| format!("  group {}", &g[..8]))
        .unwrap_or_default();
    format!(
        "{}  {}  [{}]{group}",
        p.id.fmt_short(),
        name,
        tags.join(" ")
    )
}

fn peer_json(p: &Peer) -> Value {
    json!({
        "id": p.id.to_string(),
        "name": p.alias.as_ref().unwrap_or(&p.name),
        "connected": p.connected,
        "saved": p.saved,
        "lan": p.lan,
        "ble": p.ble,
        "paired": p.paired,
        "paired_us": p.paired_us,
        "group": p.pair_group,
    })
}

fn groups_json(core: &Core, view: &GroupsView) -> Value {
    let connected: Vec<EndpointId> = core
        .peers()
        .iter()
        .filter(|p| p.connected)
        .map(|p| p.id)
        .collect();
    let groups: Vec<Value> = view
        .groups
        .iter()
        .map(|g| {
            let with = g.with.and_then(|w| g.members.iter().find(|m| m.id == w));
            let members: Vec<Value> = g
                .members
                .iter()
                .map(|m| {
                    json!({
                        "id": m.id.to_string(),
                        "name": m.name,
                        "state": m.state,
                        "online": connected.contains(&m.id),
                    })
                })
                .collect();
            json!({
                "id": g.id,
                "name": with.map(|m| &m.name).or(g.name.as_ref()).unwrap_or(&g.haiku),
                "haiku": g.haiku,
                "peer": g.with.map(|w| w.to_string()),
                "waiting": g.waiting(),
                "guest": g.guest.is_some(),
                "members": members,
            })
        })
        .collect();
    let invites: Vec<Value> = view
        .invites
        .iter()
        .map(|i| {
            json!({
                "group": i.group,
                "name": i.name.as_ref().unwrap_or(&i.haiku),
                "inviter": i.inviter.to_string(),
                "inviter_name": i.inviter_name,
            })
        })
        .collect();
    json!({ "groups": groups, "invites": invites })
}

fn pair_status(core: &Core, id: EndpointId) -> String {
    match core.peers().iter().find(|p| p.id == id) {
        Some(p) if p.mutual() => "paired: you share an implied group".into(),
        Some(p) if p.paired => {
            "paired on your side; what you send them is queued until they pair back".into()
        }
        Some(p) if p.paired_us => "not paired (they have paired with you)".into(),
        _ => "not paired".into(),
    }
}

fn file_line(f: &crate::core::FileView) -> String {
    let state = if f.preparing {
        "preparing".to_string()
    } else if f.stopped {
        "stopped".to_string()
    } else if f.mine {
        format!(
            "sharing, {} of {} got it",
            f.downloaded_by.len(),
            f.audience
        )
    } else if f.have {
        format!(
            "downloaded{}{}",
            f.saved_to
                .as_ref()
                .map(|p| format!(" to {}", p.display()))
                .unwrap_or_default(),
            if f.hosting { ", hosting" } else { "" }
        )
    } else if let Some((done, total)) = f.progress {
        format!("downloading {}/{}", format::size(done), format::size(total))
    } else if f.on_hold {
        "on hold".to_string()
    } else if f.source_online {
        "available".to_string()
    } else {
        "sender offline".to_string()
    };
    let sending: String = f
        .sending
        .iter()
        .map(|s| {
            format!(
                ", sending to {} {}/{}",
                s.to,
                format::size(s.done),
                format::size(s.total)
            )
        })
        .collect();
    format!(
        "{}  {}  {}  from {}  {}{}",
        f.id,
        f.name,
        format::size(f.size),
        if f.mine { "you" } else { &f.from_name },
        state,
        sending
    )
}

fn find_group(core: &Core, query: &str) -> Result<GroupInfo> {
    let groups = core.groups().groups;
    let q = query.to_lowercase();
    let exact: Vec<&GroupInfo> = groups
        .iter()
        .filter(|g| g.id == query || g.name.as_deref().is_some_and(|a| a.to_lowercase() == q))
        .collect();
    let hits: Vec<&GroupInfo> = if exact.len() == 1 {
        exact
    } else {
        groups
            .iter()
            .filter(|g| {
                let with_peer = g.with.is_some_and(|w| {
                    g.members.iter().any(|m| {
                        m.id == w
                            && (m.id.to_string().starts_with(&q)
                                || m.name.to_lowercase().contains(&q))
                    })
                });
                g.id.starts_with(&q)
                    || with_peer
                    || (g.with.is_none()
                        && (g.haiku.to_lowercase().contains(&q)
                            || g.name
                                .as_deref()
                                .is_some_and(|a| a.to_lowercase().contains(&q))))
            })
            .collect()
    };
    match hits.as_slice() {
        [g] => Ok((*g).clone()),
        [] => Err(anyhow!("no group matches {query:?} (see `group list`)")),
        _ => Err(anyhow!(
            "{} groups match {query:?}, be more specific",
            hits.len()
        )),
    }
}

/// Peers show up as discovery finds them, so a fresh process waits for a match.
async fn resolve_peer(core: &Core, query: &str, wait: Duration) -> Result<EndpointId> {
    let started = Instant::now();
    loop {
        match find_peer(core, query) {
            Ok(id) => return Ok(id),
            Err(err)
                if started.elapsed() > wait || err.to_string().contains("be more specific") =>
            {
                return Err(err);
            }
            Err(_) => sleep(Duration::from_millis(250)).await,
        }
    }
}

fn find_peer(core: &Core, query: &str) -> Result<EndpointId> {
    let peers = core.peers();
    let q = query.to_lowercase();
    let hits: Vec<&Peer> = peers
        .iter()
        .filter(|p| {
            let id = p.id.to_string();
            id.starts_with(&q)
                || p.name.to_lowercase().contains(&q)
                || p.alias
                    .as_deref()
                    .is_some_and(|a| a.to_lowercase().contains(&q))
        })
        .collect();
    match hits.as_slice() {
        [p] => Ok(p.id),
        [] => query
            .parse()
            .map_err(|_| anyhow!("no peer matches {query:?} (see `peers`)")),
        _ => Err(anyhow!(
            "{} peers match {query:?}, be more specific",
            hits.len()
        )),
    }
}

fn find_invite(core: &Core, query: &str) -> Result<(EndpointId, String)> {
    let q = query.to_lowercase();
    let invites = core.groups().invites;
    let hits: Vec<_> = invites
        .iter()
        .filter(|i| {
            i.group.starts_with(&q)
                || i.haiku.to_lowercase().contains(&q)
                || i.inviter_name.to_lowercase().contains(&q)
        })
        .collect();
    match hits.as_slice() {
        [i] => Ok((i.inviter, i.group.clone())),
        [] => Err(anyhow!("no invitation matches {query:?}")),
        _ => Err(anyhow!("{} invitations match {query:?}", hits.len())),
    }
}

fn find_file(core: &Core, gid: &str, query: &str) -> Result<String> {
    let v: GroupView = core.group_view(gid).context("group vanished")?;
    let q = query.to_lowercase();
    let hits: Vec<_> = v
        .files
        .iter()
        .filter(|f| f.id.starts_with(query) || f.name.to_lowercase().contains(&q))
        .collect();
    match hits.as_slice() {
        [f] => Ok(f.id.clone()),
        [] => Err(anyhow!("no file matches {query:?} (see `file list`)")),
        _ => Err(anyhow!("{} files match {query:?}, use the id", hits.len())),
    }
}
