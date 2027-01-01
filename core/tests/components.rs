// SPDX-License-Identifier: GPL-3.0-only
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Cursor,
    os::unix::fs::PermissionsExt,
    path::Path,
    time::{Duration, Instant},
};
use wine_cellar_core::{component_store::ComponentManager, components::*};

fn key(id: &str, version: &str) -> ComponentKey {
    ComponentKey {
        id: id.into(),
        version: version.into(),
        os: std::env::consts::OS.into(),
        arch: std::env::consts::ARCH.into(),
        abi: "test".into(),
    }
}
fn manifest(id: &str, version: &str, path: &Path, format: ArchiveFormat) -> ComponentManifest {
    let bytes = fs::read(path).unwrap();
    ComponentManifest {
        schema_version: 1,
        key: key(id, version),
        name: format!("{id} {version}"),
        kind: ComponentKind::Other,
        provider: "Test fixture".into(),
        license: "GPL-3.0-only".into(),
        source_url: "https://example.com/source".into(),
        dependencies: vec![],
        conflicts: vec![],
        capabilities: vec![],
        artifact: Artifact {
            url: "https://example.com/component.tar.gz".into(),
            sha256: format!("{:x}", Sha256::digest(&bytes)),
            size_bytes: Some(bytes.len() as u64),
            format,
        },
    }
}
fn tar_bytes(name: &str, kind: tar::EntryType, target: Option<&str>, contents: &[u8]) -> Vec<u8> {
    let mut output = Vec::new();
    {
        let mut build = tar::Builder::new(&mut output);
        let mut header = tar::Header::new_ustar();
        header.set_entry_type(kind);
        header.set_mode(0o4755);
        header.set_size(contents.len() as u64);
        // Raw fields deliberately allow malicious fixture names. The installer
        // must reject them, even if tar::Builder's convenience methods don't.
        header.as_mut_bytes()[..name.len()].copy_from_slice(name.as_bytes());
        if let Some(target) = target {
            header.as_mut_bytes()[157..157 + target.len()].copy_from_slice(target.as_bytes());
        }
        header.set_cksum();
        build.append(&header, Cursor::new(contents)).unwrap();
        build.finish().unwrap();
    }
    output
}
fn fixture(path: &Path, format: ArchiveFormat) {
    let mut tar = Vec::new();
    {
        let mut b = tar::Builder::new(&mut tar);
        for (name, data) in [
            ("runner/bin/test", b"not executed".as_slice()),
            ("runner/share/readme", b"documentation".as_slice()),
        ] {
            let mut h = tar::Header::new_gnu();
            h.set_mode(0o4755);
            h.set_size(data.len() as u64);
            b.append_data(&mut h, name, Cursor::new(data)).unwrap();
        }
        let mut h = tar::Header::new_gnu();
        h.set_mode(0o777);
        h.set_size(0);
        h.set_entry_type(tar::EntryType::Symlink);
        b.append_link(&mut h, "runner/bin/link", "test").unwrap();
        let mut h = tar::Header::new_gnu();
        h.set_mode(0o644);
        h.set_size(0);
        h.set_entry_type(tar::EntryType::Link);
        b.append_link(&mut h, "runner/share/hardlink", "runner/share/readme")
            .unwrap();
        b.finish().unwrap();
    }
    match format {
        ArchiveFormat::Tar => fs::write(path, tar).unwrap(),
        ArchiveFormat::TarGz => {
            use std::io::Write;
            let mut e = flate2::write::GzEncoder::new(
                fs::File::create(path).unwrap(),
                flate2::Compression::fast(),
            );
            e.write_all(&tar).unwrap();
            e.finish().unwrap();
        }
        ArchiveFormat::TarZst => {
            fs::write(path, zstd::stream::encode_all(Cursor::new(tar), 3).unwrap()).unwrap();
        }
        ArchiveFormat::TarXz => {
            use std::io::Write;
            let mut e = xz2::write::XzEncoder::new(fs::File::create(path).unwrap(), 1);
            e.write_all(&tar).unwrap();
            e.finish().unwrap();
        }
    }
}
fn wait(manager: &ComponentManager, id: &str) -> InstallTask {
    let end = Instant::now() + Duration::from_secs(15);
    loop {
        let task = manager
            .tasks()
            .unwrap()
            .into_iter()
            .find(|t| t.id == id)
            .unwrap();
        if task.status.terminal() {
            return task;
        }
        assert!(Instant::now() < end, "task timeout: {task:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}
fn install(manager: &ComponentManager, manifest: &ComponentManifest, path: &Path) -> InstallTask {
    let task = manager
        .install(InstallRequest {
            key: manifest.key.clone(),
            local_archive: Some(path.to_str().unwrap().into()),
        })
        .unwrap();
    wait(manager, &task.id)
}
#[test]
fn tar_gzip_xz_install_safe_links_and_versions() {
    let tmp = tempfile::tempdir().unwrap();
    let manager = ComponentManager::new(tmp.path().join("data"));
    for (index, format) in [
        ArchiveFormat::Tar,
        ArchiveFormat::TarGz,
        ArchiveFormat::TarXz,
    ]
    .into_iter()
    .enumerate()
    {
        let archive = tmp.path().join(format!("archive-{index}"));
        fixture(&archive, format);
        let m = manifest("test-runner", &format!("v{index}"), &archive, format);
        assert_eq!(manager.register(m.clone()).unwrap(), m);
        let task = install(&manager, &m, &archive);
        assert_eq!(task.status, TaskStatus::Succeeded, "{task:?}");
        let installed = task.installed.unwrap();
        let payload = Path::new(&installed.payload_path);
        assert_eq!(
            fs::read(payload.join("runner/bin/link")).unwrap(),
            b"not executed"
        );
        assert_eq!(
            fs::read(payload.join("runner/share/hardlink")).unwrap(),
            b"documentation"
        );
        assert_eq!(
            fs::metadata(payload.join("runner/bin/test"))
                .unwrap()
                .permissions()
                .mode()
                & 0o7777,
            0o755
        );
        assert_eq!(
            install(&manager, &m, &archive).status,
            TaskStatus::Succeeded
        );
        let mut wrong = m.clone();
        wrong.artifact.sha256 = "a".repeat(64);
        assert_eq!(
            manager.register(wrong).unwrap_err().code,
            "immutable_version"
        );
    }
    let reopened = ComponentManager::new(tmp.path().join("data"));
    assert_eq!(
        reopened
            .catalog()
            .unwrap()
            .iter()
            .filter(|e| e.installed)
            .count(),
        3
    );
}
#[test]
fn checksum_size_and_unsafe_manifest_reject() {
    let tmp = tempfile::tempdir().unwrap();
    let archive = tmp.path().join("archive");
    fixture(&archive, ArchiveFormat::Tar);
    let manager = ComponentManager::new(tmp.path().join("data"));
    let mut bad = manifest("bad", "1", &archive, ArchiveFormat::Tar);
    bad.artifact.sha256 = "0".repeat(64);
    manager.register(bad.clone()).unwrap();
    let task = install(&manager, &bad, &archive);
    assert_eq!(task.error.unwrap().code, "checksum_mismatch");
    let mut size = manifest("bad", "2", &archive, ArchiveFormat::Tar);
    size.artifact.size_bytes = Some(1);
    manager.register(size.clone()).unwrap();
    let task = install(&manager, &size, &archive);
    assert_eq!(task.status, TaskStatus::Failed);
    let mut unsafe_key = bad.clone();
    unsafe_key.key.id = "../escape".into();
    assert!(manager.register(unsafe_key).is_err());
    let mut unsafe_url = bad.clone();
    unsafe_url.key.id = "unsafe".into();
    unsafe_url.artifact.url = "file:///etc/passwd".into();
    assert!(manager.register(unsafe_url).is_err());
    let mut invalid_arch = bad.clone();
    invalid_arch.key.id = "other".into();
    invalid_arch.key.os = "android".into();
    manager.register(invalid_arch.clone()).unwrap();
    assert_eq!(
        manager
            .install(InstallRequest {
                key: invalid_arch.key,
                local_archive: None
            })
            .unwrap_err()
            .code,
        "incompatible_component"
    );
    assert!(manager.catalog().unwrap().iter().all(|e| !e.installed));
}
#[test]
fn malicious_tar_entries_never_publish() {
    let tmp = tempfile::tempdir().unwrap();
    let manager = ComponentManager::new(tmp.path().join("data"));
    let cases = [
        (
            "../escape",
            tar::EntryType::Regular,
            None,
            b"bad".as_slice(),
        ),
        (
            "/absolute",
            tar::EntryType::Regular,
            None,
            b"bad".as_slice(),
        ),
        (
            "link",
            tar::EntryType::Symlink,
            Some("../../escape"),
            b"".as_slice(),
        ),
        (
            "hard",
            tar::EntryType::Link,
            Some("../escape"),
            b"".as_slice(),
        ),
        ("fifo", tar::EntryType::Fifo, None, b"".as_slice()),
        (
            "pax",
            tar::EntryType::XHeader,
            None,
            b"19 path=bad/path\n".as_slice(),
        ),
        (
            "dir",
            tar::EntryType::Directory,
            None,
            b"malformed".as_slice(),
        ),
        (
            "broken",
            tar::EntryType::Symlink,
            Some("missing"),
            b"".as_slice(),
        ),
    ];
    for (i, (name, kind, target, data)) in cases.into_iter().enumerate() {
        let path = tmp.path().join(format!("malicious-{i}.tar"));
        fs::write(&path, tar_bytes(name, kind, target, data)).unwrap();
        let m = manifest("malicious", &i.to_string(), &path, ArchiveFormat::Tar);
        manager.register(m.clone()).unwrap();
        assert_eq!(
            install(&manager, &m, &path).status,
            TaskStatus::Failed,
            "case {i}"
        );
    }
    assert!(!tmp.path().join("escape").exists());
    assert!(manager.catalog().unwrap().iter().all(|e| !e.installed));
    assert!(
        !fs::read_dir(tmp.path().join("data/components"))
            .unwrap()
            .any(|e| e
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".install-"))
    );
}
#[test]
fn cancellation_does_not_publish_partial_version() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("large.tar");
    let bytes = vec![7u8; 32 * 1024 * 1024];
    fs::write(
        &path,
        tar_bytes("large", tar::EntryType::Regular, None, &bytes),
    )
    .unwrap();
    let manager = ComponentManager::new(tmp.path().join("data"));
    let m = manifest("cancel", "1", &path, ArchiveFormat::Tar);
    manager.register(m.clone()).unwrap();
    let started = manager
        .install(InstallRequest {
            key: m.key,
            local_archive: Some(path.to_str().unwrap().into()),
        })
        .unwrap();
    let cancelled = manager.cancel(&started.id).unwrap();
    let final_task = wait(&manager, &started.id);
    if cancelled.status == TaskStatus::Succeeded {
        assert_eq!(final_task.status, TaskStatus::Succeeded);
    } else {
        assert_eq!(final_task.status, TaskStatus::Cancelled, "{final_task:?}");
        assert!(!manager.catalog().unwrap()[0].installed);
    }
}
#[test]
fn requires_declared_dependencies_and_rejects_conflicts() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("fixture");
    fixture(&path, ArchiveFormat::Tar);
    let manager = ComponentManager::new(tmp.path().join("data"));
    let dep = manifest("dependency", "1", &path, ArchiveFormat::Tar);
    let mut parent = manifest("parent", "1", &path, ArchiveFormat::Tar);
    parent.dependencies = vec![dep.key.clone()];
    manager.register(parent.clone()).unwrap();
    let request = InstallRequest {
        key: parent.key.clone(),
        local_archive: Some(path.to_str().unwrap().into()),
    };
    assert_eq!(
        manager.install(request).unwrap_err().code,
        "dependency_missing"
    );
    manager.register(dep.clone()).unwrap();
    assert_eq!(install(&manager, &dep, &path).status, TaskStatus::Succeeded);
    assert_eq!(
        install(&manager, &parent, &path).status,
        TaskStatus::Succeeded
    );
    let mut conflict = manifest("conflict", "1", &path, ArchiveFormat::Tar);
    conflict.conflicts = vec![dep.key.clone()];
    manager.register(conflict.clone()).unwrap();
    assert_eq!(
        manager
            .install(InstallRequest {
                key: conflict.key,
                local_archive: None
            })
            .unwrap_err()
            .code,
        "component_conflict"
    );
}

fn dxvk_fixture(path: &Path, wrong_arch: bool) {
    let file = fs::File::create(path).unwrap();
    let mut tar = tar::Builder::new(file);
    for (arch, machine) in [
        ("x64", 0x8664u16),
        ("x32", if wrong_arch { 0x8664u16 } else { 0x014cu16 }),
    ] {
        for dll in DXVK_DLLS {
            let mut bytes = vec![0u8; 128];
            bytes[..2].copy_from_slice(b"MZ");
            bytes[60..64].copy_from_slice(&64u32.to_le_bytes());
            bytes[64..68].copy_from_slice(b"PE\0\0");
            bytes[68..70].copy_from_slice(&machine.to_le_bytes());
            let mut header = tar::Header::new_gnu();
            header.set_mode(0o644);
            header.set_size(bytes.len() as u64);
            tar.append_data(
                &mut header,
                format!("dxvk-fixture/{arch}/{dll}"),
                Cursor::new(bytes),
            )
            .unwrap();
        }
    }
    tar.finish().unwrap();
}
#[test]
fn dxvk_index_checks_machine_and_detects_modified_payload_and_legacy_reverify() {
    let tmp = tempfile::tempdir().unwrap();
    let archive = tmp.path().join("dxvk.tar");
    dxvk_fixture(&archive, false);
    let manager = ComponentManager::new(tmp.path().join("data"));
    let mut m = manifest("dxvk-test", "1", &archive, ArchiveFormat::Tar);
    m.kind = ComponentKind::Dxvk;
    m.key.abi = "windows-pe".into();
    manager.register(m.clone()).unwrap();
    let task = install(&manager, &m, &archive);
    assert_eq!(task.status, TaskStatus::Succeeded, "{task:?}");
    let bundle = manager.resolve_dxvk(&m.key).unwrap();
    assert_eq!(bundle.files.len(), 10);
    let payload = std::path::PathBuf::from(task.installed.unwrap().payload_path);
    let index = payload.parent().unwrap().join("dxvk-integrity.json");
    fs::remove_file(&index).unwrap();
    assert_eq!(
        manager.resolve_dxvk(&m.key).unwrap_err().code,
        "integrity_index_missing"
    );
    assert_eq!(
        install(&manager, &m, &archive).status,
        TaskStatus::Succeeded
    );
    assert!(index.is_file());
    let path = &manager.resolve_dxvk(&m.key).unwrap().files[0].source;
    let mut bytes = fs::read(path).unwrap();
    bytes[100] = 9;
    fs::write(path, &bytes).unwrap();
    assert_eq!(
        manager.resolve_dxvk(&m.key).unwrap_err().code,
        "component_modified"
    );
    fs::remove_file(&index).unwrap();
    assert_eq!(install(&manager, &m, &archive).status, TaskStatus::Failed);
    assert_eq!(fs::read(path).unwrap(), bytes);
    let wrong = tmp.path().join("wrong.tar");
    dxvk_fixture(&wrong, true);
    let mut bad = manifest("dxvk-test", "bad", &wrong, ArchiveFormat::Tar);
    bad.kind = ComponentKind::Dxvk;
    bad.key.abi = "windows-pe".into();
    manager.register(bad.clone()).unwrap();
    assert_eq!(
        install(&manager, &bad, &wrong).error.unwrap().code,
        "invalid_dxvk_dll"
    );
}

#[test]
fn bounded_gnu_long_paths_and_traversal() {
    let tmp = tempfile::tempdir().unwrap();
    let manager = ComponentManager::new(tmp.path().join("data"));
    let long = format!("root/{}.dll", "long".repeat(40));
    let valid = tmp.path().join("long.tar");
    let mut b = tar::Builder::new(fs::File::create(&valid).unwrap());
    let mut h = tar::Header::new_gnu();
    h.set_mode(0o644);
    h.set_size(4);
    b.append_data(&mut h, &long, Cursor::new(b"test")).unwrap();
    b.finish().unwrap();
    drop(b);
    let m = manifest("gnu", "1", &valid, ArchiveFormat::Tar);
    manager.register(m.clone()).unwrap();
    let task = install(&manager, &m, &valid);
    assert_eq!(task.status, TaskStatus::Succeeded, "{task:?}");
    assert_eq!(
        fs::read(Path::new(&task.installed.unwrap().payload_path).join(long)).unwrap(),
        b"test"
    );
    // Raw long-path header must not bypass the same validation as a normal name.
    for (i, bad) in [
        b"../escape\0".to_vec(),
        vec![b'x'; 4098],
        b"bad\0path\0".to_vec(),
    ]
    .into_iter()
    .enumerate()
    {
        let path = tmp.path().join(format!("bad-long-{i}.tar"));
        let mut bytes = Vec::new();
        let mut b = tar::Builder::new(&mut bytes);
        let mut h = tar::Header::new_gnu();
        h.set_entry_type(tar::EntryType::GNULongName);
        h.set_path("././@LongLink").unwrap();
        h.set_mode(0o644);
        h.set_size(bad.len() as u64);
        h.set_cksum();
        b.append(&h, Cursor::new(bad)).unwrap();
        let mut h = tar::Header::new_gnu();
        h.set_mode(0o644);
        h.set_size(4);
        b.append_data(&mut h, "ordinary", Cursor::new(b"test"))
            .unwrap();
        b.finish().unwrap();
        drop(b);
        fs::write(&path, bytes).unwrap();
        let m = manifest("gnu-unsafe", &i.to_string(), &path, ArchiveFormat::Tar);
        manager.register(m.clone()).unwrap();
        assert_eq!(install(&manager, &m, &path).status, TaskStatus::Failed);
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))]
#[test]
fn runner_versions_verified_and_tampering_detected() {
    let tmp = tempfile::tempdir().unwrap();
    let archive = tmp.path().join("runner.tar");
    let tree = tmp.path().join("fixture");
    fs::create_dir_all(tree.join("bin")).unwrap();
    for name in ["wine", "wineserver"] {
        fs::copy("/bin/true", tree.join("bin").join(name)).unwrap();
        fs::set_permissions(
            tree.join("bin").join(name),
            fs::Permissions::from_mode(0o755),
        )
        .unwrap();
    }
    for dir in ["x86_64-unix", "x86_64-windows", "i386-windows"] {
        fs::create_dir_all(tree.join("lib/wine").join(dir)).unwrap();
        fs::write(tree.join("lib/wine").join(dir).join("fixture"), b"data").unwrap();
    }
    let mut b = tar::Builder::new(fs::File::create(&archive).unwrap());
    b.append_dir_all("wine", &tree).unwrap();
    b.finish().unwrap();
    drop(b);
    let manager = ComponentManager::new(tmp.path().join("data"));
    let mut m = manifest("test-wine", "1", &archive, ArchiveFormat::Tar);
    m.kind = ComponentKind::Runner;
    m.key.abi = "glibc-wow64".into();
    manager.register(m.clone()).unwrap();
    let installed = install(&manager, &m, &archive);
    assert_eq!(installed.status, TaskStatus::Succeeded, "{installed:?}");
    let mut m2 = m.clone();
    m2.key.version = "2".into();
    manager.register(m2.clone()).unwrap();
    assert_eq!(
        install(&manager, &m2, &archive).status,
        TaskStatus::Succeeded
    );
    let runtimes = manager.managed_runtimes().unwrap();
    assert_eq!(runtimes.len(), 2);
    assert_ne!(runtimes[0].id, runtimes[1].id);
    let first = manager.resolve_runner(&runtimes[0].id).unwrap();
    assert_eq!(first, runtimes[0]);
    let payload = Path::new(&installed.installed.unwrap().payload_path).to_path_buf();
    fs::write(
        payload.join("wine/lib/wine/x86_64-unix/fixture"),
        b"modified",
    )
    .unwrap();
    assert_eq!(
        manager.resolve_runner(&first.id).unwrap_err().code,
        "component_modified"
    );
    assert!(manager.resolve_runner(&runtimes[1].id).is_ok());
}

#[test]
fn vkd3d_zstandard_archive_checks_exact_pe_machines_and_integrity() {
    let tmp = tempfile::tempdir().unwrap();
    let archive = tmp.path().join("vkd3d.tar.zst");
    let make = |path: &Path, wrong: bool| {
        let mut bytes = Vec::new();
        let mut tar = tar::Builder::new(&mut bytes);
        for (arch, machine) in [
            ("x64", 0x8664u16),
            ("x86", if wrong { 0x8664u16 } else { 0x014cu16 }),
        ] {
            for dll in VKD3D_DLLS {
                let mut pe = vec![0u8; 128];
                pe[..2].copy_from_slice(b"MZ");
                pe[60..64].copy_from_slice(&64u32.to_le_bytes());
                pe[64..68].copy_from_slice(b"PE\0\0");
                pe[68..70].copy_from_slice(&machine.to_le_bytes());
                let mut h = tar::Header::new_gnu();
                h.set_mode(0o644);
                h.set_size(pe.len() as u64);
                tar.append_data(&mut h, format!("vkd3d/{arch}/{dll}"), Cursor::new(pe))
                    .unwrap();
            }
        }
        tar.finish().unwrap();
        drop(tar);
        fs::write(
            path,
            zstd::stream::encode_all(Cursor::new(bytes), 3).unwrap(),
        )
        .unwrap();
    };
    make(&archive, false);
    let manager = ComponentManager::new(tmp.path().join("data"));
    let mut m = manifest("vkd3d-test", "3.2", &archive, ArchiveFormat::TarZst);
    m.kind = ComponentKind::Vkd3d;
    m.key.abi = "windows-pe".into();
    manager.register(m.clone()).unwrap();
    let task = install(&manager, &m, &archive);
    assert_eq!(task.status, TaskStatus::Succeeded, "{task:?}");
    let bundle = manager.resolve_vkd3d(&m.key).unwrap();
    assert_eq!(bundle.files.len(), 4);
    assert!(manager.resolve_dxvk(&m.key).is_err());
    let mut tampered = fs::read(&bundle.files[0].source).unwrap();
    tampered[100] ^= 1;
    fs::write(&bundle.files[0].source, tampered).unwrap();
    assert_eq!(
        manager.resolve_vkd3d(&m.key).unwrap_err().code,
        "component_modified"
    );
    let bad_archive = tmp.path().join("bad.tar.zst");
    make(&bad_archive, true);
    let mut bad = manifest("vkd3d-test", "bad", &bad_archive, ArchiveFormat::TarZst);
    bad.kind = ComponentKind::Vkd3d;
    bad.key.abi = "windows-pe".into();
    manager.register(bad.clone()).unwrap();
    assert_eq!(
        install(&manager, &bad, &bad_archive).status,
        TaskStatus::Failed
    );
}

#[cfg(target_os = "linux")]
fn removal_ipc(data: &Path, method: &str, params: serde_json::Value) -> serde_json::Value {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut child = Command::new(env!("CARGO_BIN_EXE_wine-cellar-core"))
        .args(["--data-dir", data.to_str().unwrap()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(
        child.stdin.take().unwrap(),
        "{}",
        serde_json::json!({"api_version":1,"id":1,"method":method,"params":params})
    )
    .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    serde_json::from_slice(&output.stdout).unwrap()
}

#[cfg(target_os = "linux")]
#[test]
fn removal_ipc_measures_actual_storage_retains_catalog_and_reinstalls() {
    use serde_json::json;
    use std::os::unix::fs::{MetadataExt, symlink};
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("data");
    let archive = tmp.path().join("removal.tar");
    fixture(&archive, ArchiveFormat::Tar);
    let manager = ComponentManager::new(data.clone());
    let m = manifest("removal", "1", &archive, ArchiveFormat::Tar);
    manager.register(m.clone()).unwrap();
    let installed = install(&manager, &m, &archive).installed.unwrap();
    let payload = Path::new(&installed.payload_path);
    let version = payload.parent().unwrap();
    let external = tmp.path().join("untouched");
    fs::write(&external, vec![0x5a; 8192]).unwrap();
    // A symlink added after staging (not from the trusted archive) must
    // never cause measurement or removal to traverse the target.
    symlink(&external, payload.join("external-link")).unwrap();
    let mut expected_logical = 0u64;
    let mut expected_allocated = 0u64;
    let mut seen = std::collections::HashSet::new();
    let mut pending = vec![version.to_path_buf()];
    while let Some(path) = pending.pop() {
        let meta = fs::symlink_metadata(&path).unwrap();
        if seen.insert((meta.dev(), meta.ino())) {
            if !meta.is_dir() {
                expected_logical += meta.len();
            }
            expected_allocated += meta.blocks() * 512;
        }
        if meta.is_dir() {
            pending.extend(fs::read_dir(path).unwrap().map(|e| e.unwrap().path()));
        }
    }
    let listing = removal_ipc(&data, "list_component_storage", serde_json::Value::Null);
    assert_eq!(listing["status"], "ok", "{listing}");
    assert_eq!(listing["result"].as_array().unwrap().len(), 1);
    let size = &listing["result"][0]["size"];
    assert_eq!(size["logical_bytes"], expected_logical);
    assert_eq!(size["allocated_bytes"], expected_allocated);
    assert_eq!(size["objects"], seen.len());
    // Hold a cross-process reference gate. This models a task in an
    // independent manager and prevents removal before its publication.
    let guard = manager.usage_guard().unwrap();
    let blocked = removal_ipc(&data, "remove_component", json!({"key":m.key}));
    assert_eq!(blocked["error"]["code"], "component_busy", "{blocked}");
    assert!(payload.exists());
    drop(guard);
    let removed = removal_ipc(&data, "remove_component", json!({"key":m.key}));
    assert_eq!(removed["status"], "ok", "{removed}");
    assert_eq!(&removed["result"]["size"], size);
    assert!(removed["result"]["cleanup_warning"].is_null());
    assert!(!version.exists());
    assert_eq!(fs::read(&external).unwrap(), vec![0x5a; 8192]);
    assert!(archive.is_file());
    let entry = manager
        .catalog()
        .unwrap()
        .into_iter()
        .find(|e| e.manifest.key == m.key)
        .unwrap();
    assert_eq!(entry.manifest, m);
    assert!(!entry.installed);
    assert!(manager.storage().unwrap().is_empty());
    assert_eq!(
        manager.remove(&m.key).unwrap_err().code,
        "component_not_installed"
    );
    assert_eq!(
        install(&manager, &m, &archive).status,
        TaskStatus::Succeeded
    );
    assert!(payload.is_dir());
}

#[cfg(target_os = "linux")]
#[test]
fn removal_refuses_installed_dependencies() {
    let tmp = tempfile::tempdir().unwrap();
    let archive = tmp.path().join("dep.tar");
    fixture(&archive, ArchiveFormat::Tar);
    let manager = ComponentManager::new(tmp.path().join("data"));
    let dep = manifest("dependency-remove", "1", &archive, ArchiveFormat::Tar);
    let mut parent = manifest("parent-remove", "1", &archive, ArchiveFormat::Tar);
    parent.dependencies.push(dep.key.clone());
    manager.register(dep.clone()).unwrap();
    manager.register(parent.clone()).unwrap();
    assert_eq!(
        install(&manager, &dep, &archive).status,
        TaskStatus::Succeeded
    );
    assert_eq!(
        install(&manager, &parent, &archive).status,
        TaskStatus::Succeeded
    );
    let blocked = manager.remove(&dep.key).unwrap_err();
    assert_eq!(blocked.code, "component_in_use");
    assert!(blocked.message.contains(&parent.name));
    manager.remove(&parent.key).unwrap();
    manager.remove(&dep.key).unwrap();
    assert!(manager.storage().unwrap().is_empty());
}

#[cfg(target_os = "linux")]
#[test]
fn removal_protects_desired_applied_transaction_snapshot_and_active_prefix() {
    use serde_json::json;
    use wine_cellar_core::{
        contracts::StorageService, domain::Template, dxvk_activation, snapshots::PrefixSnapshot,
        storage::JsonStorage,
    };
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("data");
    let archive = tmp.path().join("dxvk-remove.tar");
    dxvk_fixture(&archive, false);
    let manager = ComponentManager::new(data.clone());
    let mut m = manifest("dxvk-remove", "1", &archive, ArchiveFormat::Tar);
    m.kind = ComponentKind::Dxvk;
    m.key.abi = "windows-pe".into();
    manager.register(m.clone()).unwrap();
    let installed = install(&manager, &m, &archive).installed.unwrap();
    let bundle = manager.resolve_dxvk(&m.key).unwrap();
    let storage = JsonStorage::new(data.clone());
    let env = storage
        .create("Office removal fixture", Template::Custom)
        .unwrap();
    storage
        .set_dxvk(&env.id, Some(bundle.locked.clone()))
        .unwrap();
    let prefix = storage.prefix(&env.id).unwrap();
    let parent = prefix.parent().unwrap();
    let desired = manager.remove(&m.key).unwrap_err();
    assert_eq!(desired.code, "component_in_use");
    assert!(desired.message.contains("Office removal fixture"));
    storage.set_dxvk(&env.id, None).unwrap();
    for dir in ["system32", "syswow64"] {
        fs::create_dir_all(prefix.join("drive_c/windows").join(dir)).unwrap();
    }
    dxvk_activation::apply(&prefix, Some(&bundle)).unwrap();
    let state = parent.join(".dxvk/state.json");
    let active_state = fs::read(&state).unwrap();
    let applied = manager.remove(&m.key).unwrap_err();
    assert_eq!(applied.code, "component_in_use");
    assert!(applied.message.contains("applied"));
    dxvk_activation::apply(&prefix, None).unwrap();

    // Journal after-state protects a desired component even when the current
    // applied-state record has no reference.
    let after: serde_json::Value = serde_json::from_slice(&active_state).unwrap();
    let txn = parent.join(".dxvk/transaction");
    fs::create_dir(&txn).unwrap();
    fs::write(
        txn.join("journal.json"),
        serde_json::to_vec(&json!({
            "before":{"serial":"","active":null},
            "after":after,
            "rollback":vec![json!({"kind":"missing"});10],
            "create_originals":true
        }))
        .unwrap(),
    )
    .unwrap();
    assert_eq!(manager.remove(&m.key).unwrap_err().code, "component_in_use");
    fs::remove_dir_all(txn).unwrap();

    let originals = parent.join(".dxvk/originals");
    fs::create_dir(&originals).unwrap();
    assert_eq!(
        manager.remove(&m.key).unwrap_err().code,
        "component_reference_unknown"
    );
    fs::remove_dir(originals).unwrap();

    let records = data.join("snapshots").join(&env.id);
    let record = records.join("snapshot-fixture");
    let snapshot_data = record.join("data");
    fs::create_dir_all(snapshot_data.join(".dxvk")).unwrap();
    fs::write(snapshot_data.join(".dxvk/state.json"), active_state).unwrap();
    let snapshot = PrefixSnapshot {
        schema_version: 1,
        id: "snapshot-fixture".into(),
        environment_id: env.id.clone(),
        name: "Recovery fixture".into(),
        created_unix_ms: 1,
        managed_runtime_id: None,
        dxvk: None,
        vkd3d: None,
        tree_sha256: "0".repeat(64),
        logical_bytes: 0,
        objects: 0,
        pending_recovery: false,
    };
    fs::write(
        record.join("snapshot.json"),
        serde_json::to_vec(&snapshot).unwrap(),
    )
    .unwrap();
    let blocked = manager.remove(&m.key).unwrap_err();
    assert_eq!(blocked.code, "component_in_use");
    assert!(blocked.message.contains("Recovery fixture"));
    // Even if applied state is gone, the snapshot's desired lock protects it.
    fs::remove_dir_all(snapshot_data.join(".dxvk")).unwrap();
    fs::write(
        record.join("snapshot.json"),
        serde_json::to_vec(&PrefixSnapshot {
            dxvk: Some(bundle.locked),
            ..snapshot
        })
        .unwrap(),
    )
    .unwrap();
    assert_eq!(manager.remove(&m.key).unwrap_err().code, "component_in_use");
    // Delete only our disposable fixture record; production code never
    // deletes snapshots during component removal.
    fs::remove_dir_all(record).unwrap();

    let lock = wine_cellar_core::prefix_lock::acquire(&prefix).unwrap();
    let busy = removal_ipc(&data, "remove_component", json!({"key":m.key}));
    assert_eq!(busy["error"]["code"], "component_busy", "{busy}");
    drop(lock);
    assert!(Path::new(&installed.payload_path).exists());
    fs::write(prefix.join("user-marker"), b"must stay").unwrap();
    manager.remove(&m.key).unwrap();
    assert_eq!(fs::read(prefix.join("user-marker")).unwrap(), b"must stay");
}

#[cfg(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))]
#[test]
fn removal_refuses_live_managed_runner_and_snapshot_binding() {
    use wine_cellar_core::{
        contracts::StorageService, domain::Template, runner_binding, snapshots::PrefixSnapshot,
        storage::JsonStorage,
    };
    let tmp = tempfile::tempdir().unwrap();
    let archive = tmp.path().join("runner-remove.tar");
    let tree = tmp.path().join("fixture");
    fs::create_dir_all(tree.join("bin")).unwrap();
    for name in ["wine", "wineserver"] {
        fs::copy("/bin/true", tree.join("bin").join(name)).unwrap();
        fs::set_permissions(
            tree.join("bin").join(name),
            fs::Permissions::from_mode(0o755),
        )
        .unwrap();
    }
    for dir in ["x86_64-unix", "x86_64-windows", "i386-windows"] {
        fs::create_dir_all(tree.join("lib/wine").join(dir)).unwrap();
        fs::write(tree.join("lib/wine").join(dir).join("fixture"), b"data").unwrap();
    }
    let mut b = tar::Builder::new(fs::File::create(&archive).unwrap());
    b.append_dir_all("wine", &tree).unwrap();
    b.finish().unwrap();
    drop(b);
    let data = tmp.path().join("data");
    let manager = ComponentManager::new(data.clone());
    let mut old = manifest("wine-remove", "1", &archive, ArchiveFormat::Tar);
    old.kind = ComponentKind::Runner;
    old.key.abi = "glibc-wow64".into();
    let mut new = old.clone();
    new.key.version = "2".into();
    manager.register(old.clone()).unwrap();
    manager.register(new.clone()).unwrap();
    assert_eq!(
        install(&manager, &old, &archive).status,
        TaskStatus::Succeeded
    );
    assert_eq!(
        install(&manager, &new, &archive).status,
        TaskStatus::Succeeded
    );
    let old_id = wine_cellar_core::runner_integrity::runtime_id(&old).unwrap();
    let new_id = wine_cellar_core::runner_integrity::runtime_id(&new).unwrap();
    let storage = JsonStorage::new(data.clone());
    let env = storage.create("Bound fixture", Template::Custom).unwrap();
    let prefix = storage.prefix(&env.id).unwrap();
    runner_binding::bind(&prefix, &old_id).unwrap();
    let blocked = manager.remove(&old.key).unwrap_err();
    assert_eq!(blocked.code, "component_in_use");
    assert!(blocked.message.contains("Bound fixture"));
    // Emulate explicit switching to the other installed runner; a snapshot
    // still retains the old runner reference.
    fs::write(
        prefix.parent().unwrap().join(".runner-binding.json"),
        serde_json::to_vec(&serde_json::json!({
            "schema_version":1,"runtime_id":new_id
        }))
        .unwrap(),
    )
    .unwrap();
    let record = data.join("snapshots").join(&env.id).join("snapshot-runner");
    fs::create_dir_all(record.join("data")).unwrap();
    fs::write(
        record.join("snapshot.json"),
        serde_json::to_vec(&PrefixSnapshot {
            schema_version: 1,
            id: "snapshot-runner".into(),
            environment_id: env.id.clone(),
            name: "Old runner".into(),
            created_unix_ms: 1,
            managed_runtime_id: Some(old_id.clone()),
            dxvk: None,
            vkd3d: None,
            tree_sha256: "0".repeat(64),
            logical_bytes: 0,
            objects: 0,
            pending_recovery: false,
        })
        .unwrap(),
    )
    .unwrap();
    assert_eq!(
        manager.remove(&old.key).unwrap_err().code,
        "component_in_use"
    );
    fs::remove_dir_all(record).unwrap();
    manager.remove(&old.key).unwrap();
    assert!(manager.resolve_runner(&old_id).is_err());
    assert!(manager.resolve_runner(&new_id).is_ok());
    assert_eq!(
        manager.remove(&new.key).unwrap_err().code,
        "component_in_use"
    );
}
