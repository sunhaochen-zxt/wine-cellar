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
