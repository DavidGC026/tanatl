//! Explicit file actions: batch rename, trash management and archives (Ark, or a built-in extractor without it).
mod extract;
use crate::{
    files::{duplicate_name, operations},
    history::{self, History},
    string_arg,
};
use serde_json::{json, Value};
use std::sync::atomic::AtomicBool;
use std::{
    collections::HashSet,
    ffi::{OsStr, OsString},
    fs,
    io::ErrorKind,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

fn valid_name(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\\', '\0'])
}
pub(crate) fn rename_plan(options: &Value) -> Result<Value, String> {
    let paths = options["paths"]
        .as_array()
        .filter(|p| !p.is_empty() && p.len() <= 1000)
        .ok_or("Selecciona de 1 a 1000 elementos")?;
    let mode = options["mode"].as_str().unwrap_or("number");
    let text = options["text"].as_str().unwrap_or("");
    let replacement = options["replacement"].as_str().unwrap_or("");
    let start = options["start"].as_u64().unwrap_or(1).min(1_000_000_000);
    let digits = options["digits"].as_u64().unwrap_or(3).clamp(1, 9) as usize;
    if mode == "replace" && text.is_empty() {
        return Err("Escribe el texto que se reemplazará".into());
    }
    if mode == "number" && !valid_name(text) {
        return Err("Escribe un prefijo válido para la numeración".into());
    }
    if !matches!(mode, "number" | "replace") {
        return Err("Modo de renombrado inválido".into());
    }
    let mut targets = HashSet::new();
    let mut sources = HashSet::new();
    let mut rows = Vec::new();
    for (i, p) in paths.iter().enumerate() {
        let source = PathBuf::from(p.as_str().ok_or("Ruta inválida")?);
        if !source.is_absolute() || !sources.insert(source.clone()) {
            return Err("Rutas repetidas o no absolutas".into());
        }
        let meta = fs::symlink_metadata(&source).map_err(|e| e.to_string())?;
        let name = source
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("Nombre no representable")?;
        let next = if mode == "replace" {
            name.replace(text, replacement)
        } else {
            let suffix = if meta.is_file() {
                source
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| format!(".{e}"))
                    .unwrap_or_default()
            } else {
                String::new()
            };
            format!("{text}{:0digits$}{suffix}", start + i as u64)
        };
        if !valid_name(&next) {
            return Err(format!("Nombre inválido: {next}"));
        }
        let target = source.with_file_name(&next);
        let conflict = !targets.insert(target.clone())
            || (source != target && fs::symlink_metadata(&target).is_ok());
        rows.push(json!({"source":source,"target":target,"name":name,"newName":next,"conflict":conflict,"changed":source!=target}));
    }
    for a in &sources {
        for b in &sources {
            if a != b && a.starts_with(b) {
                return Err("No selecciones simultáneamente una carpeta y sus hijos".into());
            }
        }
    }
    Ok(json!({"ok":1,"valid":rows.iter().all(|r|r["conflict"]==false),"rows":rows}))
}
pub(crate) fn rename_batch(history: &History, options: &Value) -> Result<Value, String> {
    let plan = rename_plan(options)?;
    if plan["valid"] != true {
        return Err("Resuelve los nombres repetidos antes de aplicar".into());
    }
    // Bind execution to the reviewed paths/names, then snapshot before changing anything.
    let reviewed = options
        .get("reviewed")
        .ok_or("Revisa la vista previa antes de aplicar")?;
    if reviewed != &plan["rows"] {
        return Err("La vista previa cambió. Revísala de nuevo".into());
    }
    let mut guards = Vec::new();
    for row in plan["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["changed"] == true)
    {
        let source = PathBuf::from(row["source"].as_str().unwrap());
        let target = PathBuf::from(row["target"].as_str().unwrap());
        let guard = operations::replacement_guard(&source, &mut |_, _| Ok(()))
            .map_err(|e| e.to_string())?;
        guards.push((source, target, guard));
    }
    let mut done = Vec::new();
    for (source, target, guard) in guards {
        let result = operations::unchanged(&source, &guard)
            .map_err(|e| e.to_string())
            .and_then(|_| history::relocate(&source, &target));
        if let Err(error) = result {
            // Retain every successful move in undo if a late conflict interrupts the batch.
            history.record("Renombrar lote (parcial)", done)?;
            return Err(format!(
                "Se detuvo el lote: {error}. Puedes deshacer los cambios ya realizados."
            ));
        }
        done.push((Some(source), target));
    }
    let count = done.len();
    history.record("Renombrar lote", done)?;
    Ok(json!({"ok":1,"count":count}))
}

fn trash_source(info: &Path) -> Result<PathBuf, String> {
    Ok(info
        .parent()
        .and_then(Path::parent)
        .ok_or("Papelera inválida")?
        .join("files")
        .join(info.file_stem().ok_or("Papelera inválida")?))
}

// The trash may reuse the same basename after a restore. A path alone does
// not identify the entry that was shown when the user confirmed deletion.
fn trash_id(info: &Path) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    use std::os::unix::fs::MetadataExt;
    let mut hash = Sha256::new();
    hash.update(info.as_os_str().as_bytes());
    for path in [info, &trash_source(info)?] {
        let meta = fs::symlink_metadata(path)
            .map_err(|e| format!("No se pudo comprobar la papelera: {e}"))?;
        for value in [
            meta.dev(),
            meta.ino(),
            meta.ctime() as u64,
            meta.ctime_nsec() as u64,
            meta.len(),
        ] {
            hash.update(value.to_le_bytes());
        }
    }
    Ok(format!("{:x}", hash.finalize()))
}
pub(crate) fn trash_call(method: &str, args: &[Value]) -> Result<Value, String> {
    let mut items = trash::os_limited::list().map_err(|e| e.to_string())?;
    items.sort_by_key(|i| std::cmp::Reverse(i.time_deleted));
    if method == "trashList" {
        let mut rows = Vec::new();
        let mut unavailable = 0;
        for item in items {
            let Ok(id) = trash_id(Path::new(&item.id)) else {
                unavailable += 1;
                continue;
            };
            rows.push(json!({"id":id,"name":item.name.to_string_lossy(),"original":item.original_path(),"deleted":item.time_deleted}));
        }
        return Ok(json!({"ok":1,"items":rows,"unavailable":unavailable}));
    }
    let options = args.first().ok_or("Falta la selección de la papelera")?;
    if options["confirmed"] != true {
        return Err("Confirma la operación de papelera".into());
    }
    let ids = options["ids"]
        .as_array()
        .ok_or("Falta la selección de la papelera")?;
    // Only current backend-enumerated IDs are accepted. Empty uses the reviewed snapshot,
    // so files newly trashed by another application are never swept into this deletion.
    let requested = ids.iter().filter_map(Value::as_str).collect::<HashSet<_>>();
    let mut selected = Vec::new();
    for item in items {
        // Missing selected entries still fail the complete snapshot check below.
        let Ok(id) = trash_id(Path::new(&item.id)) else {
            continue;
        };
        if requested.contains(id.as_str()) {
            selected.push((id, item));
        }
    }
    if selected.len() != ids.len() {
        return Err("La papelera cambió. Actualiza la lista antes de continuar".into());
    }
    let mut completed = Vec::new();
    let mut errors = Vec::new();
    for (id, item) in selected {
        if trash_id(Path::new(&item.id)).as_ref() != Ok(&id) {
            errors.push("La entrada de papelera cambió. Se conserva su contenido.".to_owned());
            continue;
        }
        let result = if method == "trashRestore" {
            let info = Path::new(&item.id);
            let source = trash_source(info)?;
            let destination = item.original_path();
            fs::create_dir_all(&item.original_parent)
                .map_err(|e| e.to_string())
                .and_then(|_| history::relocate(&source, &destination))
                .and_then(|_| {
                    fs::remove_file(info)
                        .map_err(|e| format!("Restaurado; no se pudo quitar la ficha: {e}"))
                })
        } else if method == "trashEmpty" {
            trash::os_limited::purge_all([&item]).map_err(|e| e.to_string())
        } else {
            return Err("Operación de papelera inválida".into());
        };
        match result {
            Ok(()) => completed.push(id),
            Err(e) => errors.push(format!("{}: {e}", item.name.to_string_lossy())),
        }
    }
    Ok(json!({"ok":if errors.is_empty(){1}else{0},"completed":completed,"error":errors.join("\n")}))
}
pub(crate) fn archive(args: &[Value], cancel: &AtomicBool) -> Result<Value, String> {
    let action = string_arg(args, 0)?;
    let paths = args
        .get(1)
        .and_then(Value::as_array)
        .filter(|p| !p.is_empty() && p.len() <= 1000)
        .ok_or("Selecciona archivos para comprimir o extraer")?;
    let mut cmd = Command::new("ark");
    match action {
        "create" => {
            cmd.args(["--dialog", "--add", "--changetofirstpath"]);
        }
        "extract" => {
            cmd.args([
                "--dialog",
                "--batch",
                "--autodestination",
                "--autosubfolder",
            ]);
        }
        _ => return Err("Operación de archivo inválida".into()),
    };
    cmd.arg("--");
    let mut files = Vec::new();
    for path in paths {
        let path = Path::new(path.as_str().ok_or("Ruta inválida")?);
        if !path.is_absolute() {
            return Err("La ruta debe ser absoluta".into());
        }
        fs::symlink_metadata(path).map_err(|e| e.to_string())?;
        cmd.arg(path);
        files.push(path.to_path_buf());
    }
    let spawned = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let mut child = match spawned {
        Ok(child) => child,
        // Sin Ark se extrae aquí mismo; comprimir sí necesita su ventana.
        Err(e) if e.kind() == ErrorKind::NotFound && action == "extract" => {
            return Ok(extract_batch(&files, cancel));
        }
        Err(e) => {
            return Err(format!(
                "No se pudo abrir Ark. Instala ark, 7zip y unrar: {e}"
            ))
        }
    };
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(json!({"ok":1}))
}

#[cfg(test)]
fn extract_all(files: &[PathBuf]) -> Value {
    extract_batch(files, &AtomicBool::new(false))
}
fn extract_batch(files: &[PathBuf], cancel: &AtomicBool) -> Value {
    let mut budget = extract::Budget::new(cancel);
    let mut created = Vec::new();
    let mut errors = Vec::new();
    for file in files {
        if let Err(e) = budget.check() {
            errors.push(e.to_string());
            break;
        }
        match extract_one(file, &mut budget) {
            Ok(path) => created.push(path.to_string_lossy().into_owned()),
            Err(e) => errors.push(format!(
                "{}: {e}",
                file.file_name()
                    .unwrap_or(file.as_os_str())
                    .to_string_lossy()
            )),
        }
    }
    json!({"ok":if errors.is_empty(){1}else{0},"paths":created,"error":errors.join("\n")})
}

/// Extrae junto al archivo, como Ark con --autosubfolder: si el contenido es
/// una sola carpeta o archivo queda tal cual; si no, se agrupa en una carpeta
/// con el nombre del archivo. Nunca reemplaza lo que ya existe.
#[cfg(test)]
fn extract_here(file: &Path) -> Result<PathBuf, String> {
    extract_one(file, &mut extract::Budget::new(&AtomicBool::new(false)))
}

fn extract_one(file: &Path, budget: &mut extract::Budget) -> Result<PathBuf, String> {
    use std::os::{
        fd::AsRawFd,
        unix::fs::{MetadataExt, PermissionsExt},
    };
    let parent = file.parent().ok_or("Ruta inválida")?;
    let name = file.file_name().ok_or("Ruta inválida")?;
    let directory = fs::File::open(parent).map_err(|e| e.to_string())?;
    let base = PathBuf::from(format!("/proc/self/fd/{}", directory.as_raw_fd()));
    let work = tempfile::Builder::new()
        .prefix(".tanatl-extraer-")
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir_in(&base)
        .map_err(|e| e.to_string())?;
    let payload = work.path().join("contenido");
    fs::create_dir(&payload).map_err(|e| e.to_string())?;
    let root = fs::File::open(&payload).map_err(|e| e.to_string())?;
    extract::unpack(file, &root, budget).map_err(|e| e.to_string())?;
    root.sync_all().map_err(|e| e.to_string())?;
    let meta = fs::symlink_metadata(&payload).map_err(|e| e.to_string())?;
    let expected = root.metadata().map_err(|e| e.to_string())?;
    if (meta.dev(), meta.ino()) != (expected.dev(), expected.ino()) {
        return Err("El temporal cambió durante la extracción".into());
    }
    let entries = fs::read_dir(&payload)
        .and_then(|list| list.take(2).collect::<Result<Vec<_>, _>>())
        .map_err(|e| e.to_string())?;
    budget.check().map_err(|e| e.to_string())?;
    let result = match entries.as_slice() {
        [] => return Err("El archivo está vacío".into()),
        [only] => place(
            &only.path(),
            &base,
            &only.file_name(),
            only.file_type().map_err(|e| e.to_string())?.is_dir(),
        )?,
        _ => place(&payload, &base, &archive_stem(name), true)?,
    };
    let target = parent.join(result.file_name().ok_or("Destino inválido")?);
    directory.sync_all().map_err(|e| {
        format!(
            "Se publicó {} pero falló la sincronización: {e}",
            target.display()
        )
    })?;
    Ok(target)
}

const TAR_SUFFIXES: [&str; 9] = [
    ".tar", ".tar.gz", ".tgz", ".tar.bz2", ".tbz2", ".tar.xz", ".txz", ".tar.zst", ".tzst",
];

fn archive_stem(name: &OsStr) -> OsString {
    let bytes = name.as_bytes();
    let lower = bytes.to_ascii_lowercase();
    let suffix = TAR_SUFFIXES
        .iter()
        .chain(&[".zip", ".7z", ".rar", ".gz", ".bz2", ".xz", ".zst"])
        .map(|s| s.as_bytes())
        .filter(|s| lower.len() > s.len() && lower.ends_with(s))
        .map(<[u8]>::len)
        .max()
        .unwrap_or(0);
    OsStr::from_bytes(&bytes[..bytes.len() - suffix]).to_os_string()
}

fn place(source: &Path, parent: &Path, name: &OsStr, is_dir: bool) -> Result<PathBuf, String> {
    for n in 1..1000 {
        let target = if n == 1 {
            parent.join(name)
        } else {
            parent.join(duplicate_name(name, is_dir, n))
        };
        match rustix::fs::renameat_with(
            rustix::fs::CWD,
            source,
            rustix::fs::CWD,
            &target,
            rustix::fs::RenameFlags::NOREPLACE,
        ) {
            Ok(()) => return Ok(target),
            Err(rustix::io::Errno::EXIST) => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("Hay demasiados elementos con el mismo nombre".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn trash_selection_expires_when_the_same_path_is_reused() {
        let tmp = tempfile::tempdir().unwrap();
        let info = tmp.path().join("info/item.trashinfo");
        let item = tmp.path().join("files/item");
        fs::create_dir(tmp.path().join("info")).unwrap();
        fs::create_dir(tmp.path().join("files")).unwrap();
        fs::write(&info, "one").unwrap();
        fs::write(&item, "old").unwrap();
        let id = trash_id(&info).unwrap();
        fs::rename(&item, tmp.path().join("saved")).unwrap();
        fs::write(&item, "new").unwrap();
        assert_ne!(id, trash_id(&info).unwrap());
        assert_eq!(fs::read(item).unwrap(), b"new");
    }
    #[test]
    fn batch_preview_rejects_collisions_and_requires_review() {
        let t = tempfile::tempdir().unwrap();
        let a = t.path().join("a.txt");
        let b = t.path().join("b.txt");
        fs::write(&a, "a").unwrap();
        fs::write(&b, "b").unwrap();
        let mut o = json!({"paths":[a,b],"mode":"number","text":"foto-","start":1,"digits":2});
        assert!(rename_batch(&History::default(), &o).is_err());
        o["reviewed"] = rename_plan(&o).unwrap()["rows"].clone();
        let history = History::default();
        rename_batch(&history, &o).unwrap();
        assert_eq!(
            fs::read_to_string(t.path().join("foto-01.txt")).unwrap(),
            "a"
        );
        history.undo().unwrap();
        assert_eq!(fs::read_to_string(&a).unwrap(), "a");
        o["mode"] = json!("replace");
        o["text"] = json!("a");
        o["replacement"] = json!("b");
        assert_eq!(rename_plan(&o).unwrap()["valid"], false);
        o["replacement"] = json!("../bad");
        assert!(rename_plan(&o).is_err());
    }

    pub(super) fn write_zip(path: &Path, files: &[(&str, &str)]) {
        use std::io::Write;
        use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};
        let mut zip = ZipWriter::new(fs::File::create(path).unwrap());
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (name, body) in files {
            zip.start_file(*name, options).unwrap();
            zip.write_all(body.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
    }

    fn leftovers(dir: &Path) -> Vec<String> {
        fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with(".tanatl-extraer-"))
            .collect()
    }

    #[test]
    fn archive_names_lose_only_their_archive_extension() {
        for (name, stem) in [
            ("fotos.zip", "fotos"),
            ("Respaldo.TAR.GZ", "Respaldo"),
            ("código-1.2.tar.zst", "código-1.2"),
            ("datos.7z", "datos"),
            ("notas.txt", "notas.txt"),
            (".zip", ".zip"),
        ] {
            assert_eq!(archive_stem(OsStr::new(name)), OsStr::new(stem), "{name}");
        }
    }

    #[test]
    fn extracting_without_ark_groups_loose_files_and_never_replaces() {
        let t = tempfile::tempdir().unwrap();
        let file = t.path().join("fotos.zip");
        write_zip(&file, &[("a.txt", "uno"), ("sub/b.txt", "dos")]);
        let first = extract_here(&file).unwrap();
        assert_eq!(first, t.path().join("fotos"));
        assert_eq!(fs::read_to_string(first.join("a.txt")).unwrap(), "uno");
        assert_eq!(fs::read_to_string(first.join("sub/b.txt")).unwrap(), "dos");
        let second = extract_here(&file).unwrap();
        assert_eq!(second, t.path().join("fotos (2)"));
        assert_eq!(fs::read_to_string(first.join("a.txt")).unwrap(), "uno");
        assert!(leftovers(t.path()).is_empty());
    }

    #[test]
    fn extracting_one_top_folder_keeps_it_as_is() {
        let t = tempfile::tempdir().unwrap();
        let file = t.path().join("descarga.zip");
        write_zip(
            &file,
            &[
                ("proyecto/README", "hola"),
                ("proyecto/src/main.rs", "fn main(){}"),
            ],
        );
        fs::create_dir(t.path().join("proyecto")).unwrap();
        let out = extract_here(&file).unwrap();
        assert_eq!(out, t.path().join("proyecto (2)"));
        assert_eq!(fs::read_to_string(out.join("README")).unwrap(), "hola");
        assert!(fs::read_dir(t.path().join("proyecto"))
            .unwrap()
            .next()
            .is_none());
    }

    #[test]
    fn extracting_a_tarball_without_ark_works() {
        let t = tempfile::tempdir().unwrap();
        let src = t.path().join("src");
        fs::create_dir_all(src.join("docs")).unwrap();
        fs::write(src.join("docs/a.md"), "# a").unwrap();
        fs::write(src.join("b.md"), "b").unwrap();
        let file = t.path().join("notas.tar.gz");
        let made = Command::new("tar")
            .arg("-czf")
            .arg(&file)
            .arg("-C")
            .arg(&src)
            .args(["docs", "b.md"])
            .status()
            .unwrap();
        assert!(made.success());
        let out = extract_here(&file).unwrap();
        assert_eq!(out, t.path().join("notas"));
        assert_eq!(fs::read_to_string(out.join("docs/a.md")).unwrap(), "# a");
        assert_eq!(fs::read_to_string(out.join("b.md")).unwrap(), "b");
    }

    #[test]
    fn a_broken_archive_reports_the_error_and_leaves_nothing_behind() {
        let t = tempfile::tempdir().unwrap();
        let file = t.path().join("roto.zip");
        fs::write(&file, "esto no es un zip").unwrap();
        let result = extract_all(std::slice::from_ref(&file));
        assert_eq!(result["ok"], 0);
        assert!(result["error"].as_str().unwrap().starts_with("roto.zip: "));
        assert!(leftovers(t.path()).is_empty());
        assert!(!t.path().join("roto").exists());
    }

    #[test]
    fn archive_rejects_links_and_duplicate_outputs() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let source = dir.join("src");
        fs::create_dir(&source).unwrap();
        fs::write(source.join("first"), "unchanged").unwrap();
        fs::hard_link(source.join("first"), source.join("second")).unwrap();
        std::os::unix::fs::symlink("first", source.join("link")).unwrap();
        for pair in [["first", "second"], ["first", "link"], ["first", "first"]] {
            let file = dir.join("test.tar");
            assert!(Command::new("tar")
                .arg("-cf")
                .arg(&file)
                .arg("-C")
                .arg(&source)
                .args(pair)
                .status()
                .unwrap()
                .success());
            assert!(extract_here(&file).is_err());
            assert!(!dir.join("first").exists());
            assert!(leftovers(dir).is_empty());
        }
    }

    #[test]
    fn an_archive_cannot_write_outside_its_folder() {
        let t = tempfile::tempdir().unwrap();
        let file = t.path().join("trampa.zip");
        write_zip(&file, &[("../fuera.txt", "x"), ("dentro.txt", "y")]);
        assert_eq!(extract_all(std::slice::from_ref(&file))["ok"], 0);
        assert!(!t.path().join("fuera.txt").exists());
        assert!(leftovers(t.path()).is_empty());
    }
}
