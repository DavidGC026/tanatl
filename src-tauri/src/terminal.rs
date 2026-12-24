//! Native VTE sessions in the GTK container of each Explorer window.
use explorer_core::tmux;
use gtk::glib::translate::{from_glib_none, ToGlibPtr};
use gtk::{ffi, gdk, gio, glib, prelude::*};
use serde_json::{json, Value};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    ffi::{CStr, CString, OsString},
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    rc::Rc,
};
use tauri::{Emitter, WebviewWindow};

thread_local! {
    static PANELS: RefCell<HashMap<String, Rc<Panel>>> = RefCell::new(HashMap::new());
}

struct Session {
    id: u64,
    /// Saved server of an SSH session; local shells have none.
    server: Option<String>,
    /// Name of the tmux session it shows. It continues when this tab disappears.
    kept: Option<String>,
    directory: PathBuf,
    pid: Rc<Cell<Option<libc::pid_t>>>,
    terminal: gtk::Widget,
    page: gtk::ScrolledWindow,
    cancel: gio::Cancellable,
}

impl Session {
    fn current_directory(&self) -> PathBuf {
        self.pid
            .get()
            .and_then(|pid| std::fs::read_link(format!("/proc/{pid}/cwd")).ok())
            .unwrap_or_else(|| self.directory.clone())
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

struct Panel {
    window: WebviewWindow,
    root: gtk::Box,
    tabs: gtk::Notebook,
    sessions: RefCell<Vec<Session>>,
    next_id: Cell<u64>,
    /// The sessions left running by an earlier window come back once.
    restored: Cell<bool>,
}

impl Panel {
    fn new(window: &WebviewWindow) -> tauri::Result<Rc<Self>> {
        let container = window.default_vbox()?;
        let gtk_window = window.gtk_window()?;
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.set_no_show_all(true);
        root.set_size_request(-1, 200);

        let header = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        header.set_border_width(4);
        let title = gtk::Label::new(Some("Terminal"));
        title.set_xalign(0.0);
        let close = gtk::Button::from_icon_name(Some("window-close-symbolic"), gtk::IconSize::Menu);
        close.set_relief(gtk::ReliefStyle::None);
        close.set_tooltip_text(Some("Ocultar terminal (F4)"));
        header.pack_start(&title, true, true, 6);
        header.pack_end(&close, false, false, 0);

        let tabs = gtk::Notebook::new();
        tabs.set_scrollable(true);
        root.pack_start(
            &gtk::Separator::new(gtk::Orientation::Horizontal),
            false,
            false,
            0,
        );
        root.pack_start(&header, false, false, 0);
        root.pack_start(&tabs, true, true, 0);
        for child in root.children() {
            child.show_all();
        }
        container.pack_end(&root, false, false, 0);

        let panel = Rc::new(Self {
            window: window.clone(),
            root,
            tabs,
            sessions: RefCell::default(),
            next_id: Cell::new(0),
            restored: Cell::new(false),
        });
        let weak = Rc::downgrade(&panel);
        close.connect_clicked(move |_| {
            if let Some(panel) = weak.upgrade() {
                panel.hide();
            }
        });

        let label = window.label().to_owned();
        gtk_window.connect_destroy(move |_| {
            PANELS.with(|panels| panels.borrow_mut().remove(&label));
        });
        Ok(panel)
    }

    fn notify(&self, error: Option<&str>) {
        let _ = self.window.emit_to(
            self.window.label(),
            "fx:terminal-state",
            json!({"visible":self.root.is_visible(),"error":error}),
        );
    }

    fn hide(&self) {
        self.root.hide();
        let _ = self.window.with_webview(|view| view.inner().grab_focus());
        self.notify(None);
    }

    fn remove(&self, id: u64) {
        let mut sessions = self.sessions.borrow_mut();
        let Some(index) = sessions.iter().position(|session| session.id == id) else {
            return;
        };
        let session = sessions.remove(index);
        let empty = sessions.is_empty();
        drop(sessions);
        if let Some(page) = self.tabs.page_num(&session.page) {
            self.tabs.remove_page(Some(page));
        }
        if empty {
            self.hide();
        }
    }

    fn select(&self, session: &Session) {
        if let Some(page) = self.tabs.page_num(&session.page) {
            self.tabs.set_current_page(Some(page));
        }
        self.root.show();
        session.terminal.grab_focus();
        self.notify(None);
    }

    fn open(self: &Rc<Self>, directory: &Path) -> Result<(), String> {
        if let Some(session) = self.sessions.borrow().iter().find(|session| {
            session.server.is_none()
                && session.kept.is_none()
                && session.current_directory() == directory
        }) {
            self.select(session);
            return Ok(());
        }
        let shell = std::env::var_os("SHELL")
            .filter(|shell| Path::new(shell).is_absolute())
            .and_then(|shell| CString::new(shell.as_bytes()).ok())
            .unwrap_or_else(|| c"/bin/sh".to_owned());
        self.start(directory, &[shell], &Tab::folder(directory))
    }

    /// Shows the session `name`, which already runs in tmux.
    fn open_kept(self: &Rc<Self>, name: &str, directory: &Path) -> Result<(), String> {
        if let Some(session) = self
            .sessions
            .borrow()
            .iter()
            .find(|session| session.kept.as_deref() == Some(name))
        {
            self.select(session);
            return Ok(());
        }
        let argv: Vec<_> = tmux::attach(name)
            .into_iter()
            .map(|arg| CString::new(OsString::into_encoded_bytes(arg)))
            .collect::<Result<_, _>>()
            .map_err(|_| "La terminal no es válida.")?;
        // The folder can be gone while its shell continues.
        let start = if directory.is_dir() {
            directory
        } else {
            Path::new("/")
        };
        self.start(
            start,
            &argv,
            &Tab {
                kept: Some(name.into()),
                ..Tab::folder(directory)
            },
        )
    }

    /// Ends a session on request. The interface asks first if something is running in it.
    fn end(&self, id: u64) {
        let kept = self
            .sessions
            .borrow()
            .iter()
            .find(|session| session.id == id)
            .and_then(|session| session.kept.clone());
        let Some(name) = kept else {
            return self.remove(id);
        };
        let window = self.window.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let live = tmux::sessions().unwrap_or_default();
            let running = live
                .iter()
                .find(|session| session.name == name)
                .and_then(tmux::Live::running);
            let state = match running {
                Some(program) => json!({"ending":{"name":name,"program":program}}),
                // The tab goes away by itself when its session ends.
                None => match tmux::end(&name) {
                    Ok(()) => return,
                    Err(error) => json!({"error":error}),
                },
            };
            let _ = window.emit_to(window.label(), "fx:terminal-state", state);
        });
    }

    fn open_server(self: &Rc<Self>, home: &Path, server: &Server) -> Result<(), String> {
        if let Some(session) = self
            .sessions
            .borrow()
            .iter()
            .find(|session| session.server.as_deref() == Some(&server.id))
        {
            self.select(session);
            return Ok(());
        }
        // The arguments stay separate from this fixed script. Without the pause, the
        // tab would close before the user could read why ssh failed.
        let mut argv = vec![
            c"/bin/sh".to_owned(),
            c"-c".to_owned(),
            if server.persistent {
                RETURNING
            } else {
                c"\"$@\"; r=$?; if [ $r -eq 255 ]; then printf '\\n%s' 'La conexión SSH terminó. Pulsa Entrar para cerrar.'; read -r _; fi"
            }
            .to_owned(),
            c"tanatl-ssh".to_owned(),
        ];
        if server.persistent {
            argv.push(if server.keyed { c"auto" } else { c"ask" }.to_owned());
        }
        for arg in &server.argv {
            argv.push(CString::new(arg.as_str()).map_err(|_| "La conexión SSH no es válida.")?);
        }
        self.start(
            home,
            &argv,
            &Tab {
                name: server.name.clone(),
                tooltip: format!("SSH · {}", server.name),
                server: Some(server.id.clone()),
                kept: None,
                setup: false,
                close: if server.persistent {
                    "Cerrar pestaña. El trabajo sigue en el servidor"
                } else {
                    "Cerrar sesión de terminal"
                },
            },
        )
    }

    fn start(
        self: &Rc<Self>,
        directory: &Path,
        argv: &[CString],
        info: &Tab,
    ) -> Result<(), String> {
        let working_directory = CString::new(directory.as_os_str().as_bytes())
            .map_err(|_| "La ruta de la terminal contiene un carácter inválido.")?;

        let terminal = vte::create();
        let page = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        page.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        page.set_min_content_height(120);
        page.set_propagate_natural_height(false);
        page.add(&terminal);

        let tab = gtk::Box::new(gtk::Orientation::Horizontal, 5);
        let title = gtk::Label::new(Some(&info.name));
        title.set_tooltip_text(Some(&info.tooltip));
        title.set_ellipsize(gtk::pango::EllipsizeMode::End);
        title.set_max_width_chars(23);
        // Without a minimum, an ellipsized label shows only the dots.
        title.set_width_chars(info.name.chars().count().min(23) as i32);
        let close = gtk::Button::from_icon_name(Some("window-close-symbolic"), gtk::IconSize::Menu);
        close.set_relief(gtk::ReliefStyle::None);
        close.set_tooltip_text(Some(info.close));
        tab.pack_start(&title, true, true, 0);
        tab.pack_end(&close, false, false, 0);
        tab.show_all();
        self.tabs.append_page(&page, Some(&tab));
        page.show_all();

        let id = self.next_id.get();
        self.next_id.set(id + 1);
        let weak = Rc::downgrade(self);
        close.connect_clicked(move |_| {
            if let Some(panel) = weak.upgrade() {
                panel.end(id);
            }
        });
        let weak = Rc::downgrade(self);
        let setup = info.setup;
        terminal.connect_local("child-exited", false, move |_| {
            let weak = weak.clone();
            glib::idle_add_local_once(move || {
                if let Some(panel) = weak.upgrade() {
                    panel.remove(id);
                    if setup {
                        let state = json!({"setup":true});
                        let _ =
                            panel
                                .window
                                .emit_to(panel.window.label(), "fx:terminal-state", state);
                    }
                }
            });
            None
        });

        let weak = Rc::downgrade(self);
        terminal.connect_key_press_event(move |widget, event| {
            use gdk::{keys::constants as keys, ModifierType as Mods};
            let modifiers = event.state()
                & (Mods::CONTROL_MASK | Mods::SHIFT_MASK | Mods::MOD1_MASK | Mods::SUPER_MASK);
            if event.keyval() == keys::F4 && (modifiers.is_empty() || modifiers == Mods::SHIFT_MASK)
            {
                if let Some(panel) = weak.upgrade() {
                    panel.hide();
                }
                return glib::Propagation::Stop;
            }
            if modifiers == (Mods::CONTROL_MASK | Mods::SHIFT_MASK) {
                match event.keyval() {
                    keys::c | keys::C => vte::copy(widget),
                    keys::v | keys::V => vte::paste(widget),
                    _ => return glib::Propagation::Proceed,
                }
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });

        let pid = Rc::new(Cell::new(None));
        let cancel = gio::Cancellable::new();
        let session = Session {
            id,
            server: info.server.clone(),
            kept: info.kept.clone(),
            directory: directory.to_owned(),
            pid: pid.clone(),
            terminal: terminal.clone(),
            page,
            cancel: cancel.clone(),
        };
        self.select(&session);
        self.sessions.borrow_mut().push(session);

        let weak = Rc::downgrade(self);
        let spawn_cancellable = cancel.clone();
        vte::spawn(
            &terminal,
            &working_directory,
            argv,
            &cancel,
            move |result| match result {
                Ok(child) => pid.set(Some(child)),
                Err(error) if !spawn_cancellable.is_cancelled() => {
                    if let Some(panel) = weak.upgrade() {
                        panel.remove(id);
                        panel.notify(Some(&error));
                    }
                }
                Err(_) => (),
            },
        );
        Ok(())
    }
}

/// Runs ssh again after a cut, because the work continues in tmux on the server. Alone
/// only with a saved key and once a connection lasted: a password needs the user, and a
/// server that never answered needs a look at the message.
const RETURNING: &CStr = c"mode=$1; shift; held=; wait=1
while :; do
  start=$(date +%s); \"$@\"; r=$?
  [ \"$r\" -eq 255 ] || exit \"$r\"
  if [ $(($(date +%s) - start)) -ge 12 ]; then held=1; wait=1; fi
  printf '\\033[?1049l\\033[?1000l\\033[?1002l\\033[?1003l\\033[?1006l\\033[?2004l\\033[?25h\\033[0m\\n'
  if [ \"$mode$held\" = auto1 ]; then
    echo 'Se perdió la conexión. Tu trabajo sigue en el servidor. Tanatl está intentando volver…'
    sleep \"$wait\"; wait=$((wait * 2)); [ \"$wait\" -le 15 ] || wait=15
  else
    printf %s 'La conexión SSH terminó. Pulsa Entrar para volver a conectar o cierra la pestaña.'
    read -r _ || exit 1
  fi
done";

struct Tab {
    name: String,
    tooltip: String,
    server: Option<String>,
    kept: Option<String>,
    /// Tells the interface when it ends.
    setup: bool,
    close: &'static str,
}
impl Tab {
    fn folder(directory: &Path) -> Self {
        Self {
            name: directory
                .file_name()
                .unwrap_or(directory.as_os_str())
                .to_string_lossy()
                .into(),
            tooltip: directory.to_string_lossy().into(),
            server: None,
            kept: None,
            setup: false,
            close: "Cerrar sesión de terminal",
        }
    }
}

/// An SSH session prepared by the core for a saved server.
pub(crate) struct Server {
    pub id: String,
    pub name: String,
    pub argv: Vec<String>,
    pub persistent: bool,
    pub keyed: bool,
}

/// What the windows show, read before asking tmux outside the GTK thread.
#[derive(Default)]
struct Shown {
    hidden: bool,
    here: HashSet<String>,
    elsewhere: HashSet<String>,
    restored: bool,
}

pub(crate) async fn open(
    window: &WebviewWindow,
    path: String,
    toggle: bool,
    persistent: bool,
) -> Result<Value, String> {
    // Pressing F4 twice must not start two sessions.
    static OPENING: tauri::async_runtime::Mutex<()> = tauri::async_runtime::Mutex::const_new(());
    let _guard = OPENING.lock().await;
    let shown = with_panel(window, move |host| {
        let mut shown = Shown::default();
        PANELS.with(|panels| {
            for (label, panel) in panels.borrow().iter() {
                let own = label == host.label();
                if own {
                    shown.restored = panel.restored.get();
                    if toggle && panel.root.is_visible() {
                        panel.hide();
                        shown.hidden = true;
                    }
                }
                let names = panel.sessions.borrow();
                let names = names.iter().filter_map(|session| session.kept.clone());
                if own {
                    shown.here.extend(names);
                } else {
                    shown.elsewhere.extend(names);
                }
            }
        });
        Ok(shown)
    })
    .await?;
    if shown.hidden {
        return Ok(json!({"ok":1}));
    }
    let path = PathBuf::from(path);
    if !path.is_absolute() {
        return Err("Abre una carpeta para iniciar la terminal.".into());
    }
    let kept = if persistent {
        let path = path.clone();
        tauri::async_runtime::spawn_blocking(move || keep(&path, &shown))
            .await
            .map_err(|error| error.to_string())??
    } else {
        None
    };
    with_panel(window, move |host| {
        let panel = panel(host)?;
        let Some(sessions) = kept else {
            return panel.open(&path);
        };
        panel.restored.set(true);
        // The last one stays in front.
        for (name, directory) in &sessions {
            panel.open_kept(name, directory)?;
        }
        Ok(())
    })
    .await?;
    Ok(json!({"ok":1}))
}

/// The sessions to show, with the one of `path` at the end. Nothing without tmux.
fn keep(path: &Path, shown: &Shown) -> Result<Option<Vec<(String, PathBuf)>>, String> {
    let Some(live) = tmux::sessions() else {
        return Ok(None);
    };
    let wanted = live
        .iter()
        .find(|session| session.directory == path && !shown.elsewhere.contains(&session.name))
        .map(|session| session.name.clone());
    let mut open: Vec<_> = live
        .iter()
        .filter(|session| {
            !shown.restored
                && wanted.as_ref() != Some(&session.name)
                && !shown.here.contains(&session.name)
                && !shown.elsewhere.contains(&session.name)
        })
        .map(|session| (session.name.clone(), session.directory.clone()))
        .collect();
    let name = match wanted {
        Some(name) => name,
        None => {
            let name = tmux::free_name(&live);
            tmux::create(&name, path, live.is_empty())?;
            name
        }
    };
    open.push((name, path.to_owned()));
    Ok(Some(open))
}

/// Runs in sight the command that prepares this computer. The user types the password
/// of the system there, so Tanatl never receives it.
pub(crate) async fn prepare(window: &WebviewWindow, command: String) -> Result<Value, String> {
    const RUN: &CStr = c"printf '\\n%s\\n\\n' \"$1\"
/bin/sh -c \"$1\" && exit
printf '\\n%s' 'No se completó. Lee el mensaje de arriba. Si no se encontró un paquete, actualiza el sistema e inténtalo de nuevo. Pulsa Entrar para cerrar.'
read -r _";
    let command = CString::new(command).map_err(|_| "La orden no es válida.")?;
    with_panel(window, move |host| {
        let argv = [
            c"/bin/sh".to_owned(),
            c"-c".to_owned(),
            RUN.to_owned(),
            c"tanatl-preparar".to_owned(),
            command,
        ];
        let mut tab = Tab::folder(&glib::home_dir());
        tab.name = "Preparar esta PC".into();
        tab.setup = true;
        panel(host)?.start(&glib::home_dir(), &argv, &tab)
    })
    .await?;
    Ok(json!({"ok":1}))
}

/// Ends a persistent session after the interface asked.
pub(crate) async fn end(name: String) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || tmux::end(&name))
        .await
        .map_err(|error| error.to_string())??;
    Ok(json!({"ok":1}))
}

pub(crate) async fn open_server(
    window: &WebviewWindow,
    home: PathBuf,
    server: Server,
) -> Result<Value, String> {
    with_panel(window, move |host| panel(host)?.open_server(&home, &server)).await?;
    Ok(json!({"ok":1}))
}

/// The panel of this window, created on first use. Only for the GTK thread.
fn panel(host: &WebviewWindow) -> Result<Rc<Panel>, String> {
    if let Some(panel) = PANELS.with(|panels| panels.borrow().get(host.label()).cloned()) {
        return Ok(panel);
    }
    let panel = Panel::new(host).map_err(|e| e.to_string())?;
    PANELS.with(|panels| {
        panels
            .borrow_mut()
            .insert(host.label().to_owned(), panel.clone())
    });
    Ok(panel)
}

async fn with_panel<T: Send + 'static>(
    window: &WebviewWindow,
    action: impl FnOnce(&WebviewWindow) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    if window.label() != "main" && !window.label().starts_with(crate::windows::SECONDARY_PREFIX) {
        return Err("La terminal se abre en las ventanas del explorador.".into());
    }
    let (send, mut receive) = tauri::async_runtime::channel(1);
    let host = window.clone();
    window
        .run_on_main_thread(move || {
            let _ = send.try_send(action(&host));
        })
        .map_err(|e| e.to_string())?;
    receive
        .recv()
        .await
        .ok_or_else(|| "No se pudo abrir la terminal.".to_owned())?
}

mod vte {
    use super::*;
    use libc::{c_char, c_int, c_long, c_uint, c_void};

    type Terminal = ffi::GtkWidget;
    type Done = Box<dyn FnOnce(Result<libc::pid_t, String>)>;

    #[link(name = "vte-2.91")]
    extern "C" {
        fn vte_terminal_new() -> *mut Terminal;
        fn vte_terminal_set_size(terminal: *mut Terminal, cols: c_long, rows: c_long);
        fn vte_terminal_set_scrollback_lines(terminal: *mut Terminal, lines: c_long);
        fn vte_terminal_set_color_background(
            terminal: *mut Terminal,
            color: *const gdk::ffi::GdkRGBA,
        );
        fn vte_terminal_set_color_foreground(
            terminal: *mut Terminal,
            color: *const gdk::ffi::GdkRGBA,
        );
        fn vte_terminal_copy_clipboard_format(terminal: *mut Terminal, format: c_uint);
        fn vte_terminal_paste_clipboard(terminal: *mut Terminal);
        fn vte_terminal_spawn_async(
            terminal: *mut Terminal,
            pty_flags: c_uint,
            working_directory: *const c_char,
            argv: *mut *mut c_char,
            envv: *mut *mut c_char,
            spawn_flags: glib::ffi::GSpawnFlags,
            child_setup: glib::ffi::GSpawnChildSetupFunc,
            child_setup_data: *mut c_void,
            child_setup_destroy: glib::ffi::GDestroyNotify,
            timeout: c_int,
            cancellable: *mut gio::ffi::GCancellable,
            callback: extern "C" fn(
                *mut Terminal,
                libc::pid_t,
                *mut glib::ffi::GError,
                *mut c_void,
            ),
            user_data: *mut c_void,
        );
    }

    // All widgets passed to these wrappers originate from the VTE constructor.
    pub(super) fn create() -> gtk::Widget {
        unsafe {
            let terminal = vte_terminal_new();
            vte_terminal_set_size(terminal, 80, 8);
            vte_terminal_set_scrollback_lines(terminal, 4000);
            vte_terminal_set_color_background(
                terminal,
                gdk::RGBA::new(0.08, 0.09, 0.10, 1.0).to_glib_none().0,
            );
            vte_terminal_set_color_foreground(
                terminal,
                gdk::RGBA::new(0.93, 0.93, 0.92, 1.0).to_glib_none().0,
            );
            from_glib_none(terminal)
        }
    }

    pub(super) fn copy(widget: &gtk::Widget) {
        unsafe { vte_terminal_copy_clipboard_format(widget.to_glib_none().0, 1) };
        // VTE_FORMAT_TEXT
    }

    pub(super) fn paste(widget: &gtk::Widget) {
        unsafe { vte_terminal_paste_clipboard(widget.to_glib_none().0) };
    }

    pub(super) fn spawn(
        widget: &gtk::Widget,
        directory: &CStr,
        argv: &[CString],
        cancel: &gio::Cancellable,
        done: impl FnOnce(Result<libc::pid_t, String>) + 'static,
    ) {
        extern "C" fn complete(
            _: *mut Terminal,
            pid: libc::pid_t,
            error: *mut glib::ffi::GError,
            data: *mut c_void,
        ) {
            // VTE invokes this callback exactly once, including on cancellation.
            let done = unsafe { *Box::from_raw(data.cast::<Done>()) };
            if error.is_null() {
                done(Ok(pid));
            } else {
                let message = unsafe { CStr::from_ptr((*error).message) }.to_string_lossy();
                done(Err(format!("No se pudo iniciar la terminal: {message}")));
            }
        }

        let mut argv: Vec<_> = argv
            .iter()
            .map(|arg| arg.as_ptr().cast_mut())
            .chain([std::ptr::null_mut()])
            .collect();
        let data = Box::into_raw(Box::new(Box::new(done) as Done));
        // The async API copies argv and the working directory before returning.
        unsafe {
            vte_terminal_spawn_async(
                widget.to_glib_none().0,
                0,
                directory.as_ptr(),
                argv.as_mut_ptr(),
                std::ptr::null_mut(),
                0,
                None,
                std::ptr::null_mut(),
                None,
                15000,
                cancel.to_glib_none().0,
                complete,
                data.cast(),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        io::Write,
        os::unix::fs::PermissionsExt,
        process::{Command, Stdio},
    };

    /// Runs the script of a persistent SSH tab with a server that cuts `cuts` times and a
    /// clock that advances `seconds` in each connection.
    fn returning(mode: &str, cuts: u32, seconds: u32, typed: &str) -> (Option<i32>, u32, String) {
        let dir = tempfile::tempdir().unwrap();
        let program = |name: &str, body: &str| {
            let path = dir.path().join(name);
            fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        };
        let next = |file: &str, step: u32| {
            format!("n=$(cat {file} 2>/dev/null || echo 0); n=$((n + {step})); echo $n > {file}")
        };
        program(
            "ssh",
            &format!("{}; [ $n -gt {cuts} ] || exit 255", next("tries", 1)),
        );
        program("date", &format!("{}; echo $n", next("clock", seconds)));
        program("sleep", "echo espera $1");
        let mut child = Command::new("/bin/sh")
            .arg("-c")
            .arg(RETURNING.to_str().unwrap())
            .args(["tanatl-ssh", mode, "ssh", "-t", "casa"])
            .current_dir(dir.path())
            .env("PATH", format!("{}:/usr/bin:/bin", dir.path().display()))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(typed.as_bytes())
            .unwrap();
        let output = child.wait_with_output().unwrap();
        let tries = fs::read_to_string(dir.path().join("tries")).unwrap();
        (
            output.status.code(),
            tries.trim().parse().unwrap(),
            String::from_utf8(output.stdout).unwrap(),
        )
    }

    #[test]
    fn a_cut_session_returns_alone_only_with_a_key_and_after_it_lasted() {
        let (code, tries, text) = returning("auto", 6, 20, "");
        assert_eq!((code, tries), (Some(0), 7));
        assert!(!text.contains("Pulsa Entrar"), "{text}");
        // A server that never answered waits for the user, and so does a password.
        for (mode, seconds) in [("auto", 1), ("ask", 20)] {
            let (code, tries, text) = returning(mode, 1, seconds, "\n");
            assert_eq!((code, tries), (Some(0), 2), "{mode}");
            assert!(text.contains("Pulsa Entrar") && !text.contains("espera"));
            assert_eq!(returning(mode, 9, seconds, "").1, 1, "The tab was closed");
        }
    }
}
