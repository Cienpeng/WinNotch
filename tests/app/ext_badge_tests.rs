use std::path::Path;

use super::{BadgeTone, resolve_ext_badge};

#[test]
fn resolves_folders_to_amber_folder_badge() {
    let spec = resolve_ext_badge(true, Path::new(r"C:\Work\archive.zip"));
    assert!(spec.is_dir);
    assert_eq!(spec.tone, BadgeTone::Folder);
    assert!(spec.label.is_empty());
}

#[test]
fn resolves_multi_extension_uppercase_and_friendly_mappings() {
    let tar_gz = resolve_ext_badge(false, Path::new("release.tar.gz"));
    assert_eq!(tar_gz.label, "GZ");
    assert_eq!(tar_gz.tone, BadgeTone::Archive);

    let jpeg = resolve_ext_badge(false, Path::new("PHOTO.JPEG"));
    assert_eq!(jpeg.label, "JPG");
    assert_eq!(jpeg.tone, BadgeTone::Image);

    let md = resolve_ext_badge(false, Path::new("README.MarkDown"));
    assert_eq!(md.label, "MD");
    assert_eq!(md.tone, BadgeTone::Doc);

    let yml = resolve_ext_badge(false, Path::new("config.YAML"));
    assert_eq!(yml.label, "YML");
    assert_eq!(yml.tone, BadgeTone::Code);

    let docx = resolve_ext_badge(false, Path::new("report.DOCX"));
    assert_eq!(docx.label, "DOCX");
    assert_eq!(docx.tone, BadgeTone::Doc);

    let xlsx = resolve_ext_badge(false, Path::new("budget.xlsx"));
    assert_eq!(xlsx.label, "XLSX");
    assert_eq!(xlsx.tone, BadgeTone::Sheet);

    let pdf = resolve_ext_badge(false, Path::new("manual.PDF"));
    assert_eq!(pdf.label, "PDF");
    assert_eq!(pdf.tone, BadgeTone::Pdf);

    let mp4 = resolve_ext_badge(false, Path::new("clip.MP4"));
    assert_eq!(mp4.label, "MP4");
    assert_eq!(mp4.tone, BadgeTone::Media);

    let exe = resolve_ext_badge(false, Path::new("setup.EXE"));
    assert_eq!(exe.label, "EXE");
    assert_eq!(exe.tone, BadgeTone::Executable);
}

#[test]
fn resolves_no_extension_and_truncates_overlong_extensions() {
    let plain = resolve_ext_badge(false, Path::new("LICENSE"));
    assert_eq!(plain.label, "FILE");
    assert_eq!(plain.tone, BadgeTone::Other);

    let dotfile = resolve_ext_badge(false, Path::new(".gitignore"));
    assert_eq!(dotfile.label, "FILE");
    assert_eq!(dotfile.tone, BadgeTone::Other);

    let long_ext = resolve_ext_badge(false, Path::new("movie.torrent"));
    assert_eq!(long_ext.label, "TORR");
    assert_eq!(long_ext.tone, BadgeTone::Other);
}
