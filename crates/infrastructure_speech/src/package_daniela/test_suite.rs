use super::*;
use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};

static SEQUENCE: AtomicUsize = AtomicUsize::new(0);
const MANIFEST: &str = "version_formato=1\nvoz=es_AR-daniela-high\nformato=f32le\ncanales=1\nfrecuencia_hz=22050\nclaves=2\ntextos_unicos=1\n";
struct FileFolder(std::path::PathBuf);
impl FileFolder {
    fn new_instance() -> Self {
        let file_path = std::env::temp_dir().join(format!(
            "paquete-daniela-{}-{}",
            std::process::id(),
            SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&file_path).unwrap();
        fs::write(file_path.join("manifiesto.txt"), MANIFEST).unwrap();
        fs::write(
            file_path.join("indice.tsv"),
            "clave\toffset_muestras\tlongitud_muestras\nprimera\t0\t2\nalias\t0\t2\n",
        )
        .unwrap();
        let audio: Vec<u8> = [0.25_f32, -0.5]
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect();
        fs::write(file_path.join("audio.f32le"), audio).unwrap();
        Self(file_path)
    }
}
impl Drop for FileFolder {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn valid_package_copies_in_parts_and_survives_file_removal() {
    let folder = FileFolder::new_instance();
    let bundle = PackageDaniela::open_resource(&folder.0).unwrap();
    fs::remove_file(folder.0.join("audio.f32le")).unwrap();
    let clip = bundle.search_key("primera").unwrap();
    assert_eq!(ClipDaniela::FREQUENCY_HZ, 22_050_u32);
    assert_eq!(clip.sequence_length(), 2);
    assert_eq!(clip.samples().collect::<Vec<_>>(), [0.25, -0.5]);
    let mut destination = [9.0; 3];
    assert_eq!(clip.copy_pcm(1, &mut destination), 1);
    assert_eq!(destination, [-0.5, 9.0, 9.0]);
    assert_eq!(clip.copy_pcm(usize::MAX, &mut destination), 0);
    assert_eq!(clip.copy_pcm(0, &mut []), 0);
    assert!(bundle.search_key("ausente").is_none());
    assert_eq!(
        bundle
            .search_key("alias")
            .unwrap()
            .samples()
            .collect::<Vec<_>>(),
        [0.25, -0.5]
    );
}

#[test]
fn rejects_corrupt_files_and_contents() {
    let cases = [
        (
            "manifiesto.txt",
            MANIFEST
                .replace("version_formato=1", "version_formato=2")
                .into_bytes(),
        ),
        (
            "indice.tsv",
            b"clave\toffset_muestras\tlongitud_muestras\nprimera\t0\t3\n".to_vec(),
        ),
        (
            "indice.tsv",
            b"clave\toffset_muestras\tlongitud_muestras\nprimera\t0\t1\nalias\t1\t1\n".to_vec(),
        ),
        ("audio.f32le", vec![0; 8]),
        ("audio.f32le", f32::NAN.to_le_bytes().repeat(2)),
        ("audio.f32le", vec![1; 7]),
    ];
    for (object_name, contents_value) in cases {
        let folder = FileFolder::new_instance();
        fs::write(folder.0.join(object_name), contents_value).unwrap();
        assert!(
            PackageDaniela::open_resource(&folder.0).is_err(),
            "{object_name}"
        );
    }
}

// The limit itself is read and judged by its contents; one byte more is not opened.
#[test]
fn a_manifest_over_the_limit_is_not_opened() {
    let error_of = |length| {
        let folder = FileFolder::new_instance();
        fs::write(folder.0.join("manifiesto.txt"), vec![b'a'; length]).unwrap();
        PackageDaniela::open_resource(&folder.0).err().unwrap()
    };
    let limit = usize::try_from(MAX_MANIFEST).unwrap();
    assert!(matches!(error_of(limit), ErrorPackageDaniela::Invalid));
    assert!(matches!(
        error_of(limit + 1),
        ErrorPackageDaniela::Mapping {
            file_item: "manifiesto.txt",
            ..
        }
    ));
}

#[test]
fn identifies_missing_package_file() {
    let folder = FileFolder::new_instance();
    fs::remove_file(folder.0.join("manifiesto.txt")).unwrap();
    let error = PackageDaniela::open_resource(&folder.0).err().unwrap();
    assert!(matches!(
        error,
        ErrorPackageDaniela::Mapping {
            file_item: "manifiesto.txt",
            ..
        }
    ));
    assert_eq!(
        error.to_string(),
        "no se pudo abrir manifiesto.txt del paquete"
    );
}
