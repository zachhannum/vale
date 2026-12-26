//! The kinds of files that the app imports, and their types in the file
//! picker of each system.

use std::path::Path;

/// The files that one command imports.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum FileKind {
    /// The image of a height layer or of a raster layer.
    Heightmap,
    /// The image of an image layer.
    LayerImage,
    GeoJson,
    /// The legend image of a color ramp.
    RampImage,
    Symbol,
}

impl FileKind {
    pub const ALL: [FileKind; 5] = [
        FileKind::Heightmap,
        FileKind::LayerImage,
        FileKind::GeoJson,
        FileKind::RampImage,
        FileKind::Symbol,
    ];

    /// The extensions of the files, with no dot.
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            FileKind::Heightmap => &["png", "tif", "tiff"],
            FileKind::LayerImage => &["png", "tif", "tiff", "psd"],
            FileKind::GeoJson => &["geojson", "json"],
            FileKind::RampImage => &["png", "jpg", "jpeg"],
            FileKind::Symbol => &["svg"],
        }
    }

    /// The type identifiers of iOS.
    pub fn apple_types(self) -> &'static [&'static str] {
        match self {
            FileKind::Heightmap => &["public.png", "public.tiff"],
            FileKind::LayerImage => &["public.png", "public.tiff", "com.adobe.photoshop-image"],
            FileKind::GeoJson => &["public.geojson", "public.json"],
            FileKind::RampImage => &["public.png", "public.jpeg"],
            FileKind::Symbol => &["public.svg-image"],
        }
    }

    /// The MIME types of Android. Many file providers have no type for a
    /// GeoJSON file, and they give it the type of unknown bytes.
    pub fn mime_types(self) -> &'static [&'static str] {
        match self {
            FileKind::Heightmap => &["image/png", "image/tiff"],
            FileKind::LayerImage => &[
                "image/png",
                "image/tiff",
                "image/vnd.adobe.photoshop",
                "image/x-photoshop",
                "application/x-photoshop",
                "application/photoshop",
            ],
            FileKind::GeoJson => &[
                "application/geo+json",
                "application/vnd.geo+json",
                "application/json",
                UNKNOWN,
            ],
            FileKind::RampImage => &["image/png", "image/jpeg"],
            FileKind::Symbol => &["image/svg+xml"],
        }
    }

    /// True if the extension of the file is one of the kind.
    pub fn accepts(self, path: &Path) -> bool {
        let ext = path.extension().and_then(|e| e.to_str());
        ext.is_some_and(|e| self.extensions().contains(&e.to_ascii_lowercase().as_str()))
    }
}

/// The MIME type of a file with no other type.
const UNKNOWN: &str = "application/octet-stream";

/// The MIME type of an export file.
pub fn export_mime_type(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()) {
        Some("pdf") => "application/pdf",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("tif") => "image/tiff",
        _ => UNKNOWN,
    }
}

/// The name of the copy of a picked file. Another app gives `name`, so the
/// result has no folder in it. A name with no extension of the app gets the
/// extension of the MIME type `mime`.
pub fn import_name(name: Option<&str>, mime: Option<&str>) -> String {
    let name = name.unwrap_or_default();
    let name = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let name = name.replace('\0', "");
    let name = match name.trim() {
        "" | "." | ".." => "file",
        name => name,
    };
    if (FileKind::ALL.iter()).any(|kind| kind.accepts(Path::new(name))) {
        return name.to_string();
    }
    let ext = match mime.unwrap_or_default() {
        "image/png" => "png",
        "image/tiff" => "tif",
        "image/jpeg" => "jpg",
        "image/svg+xml" => "svg",
        "application/geo+json" | "application/vnd.geo+json" | "application/json" => "json",
        mime if mime.ends_with("photoshop") => "psd",
        _ => return name.to_string(),
    };
    format!("{name}.{ext}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_has_the_types_of_its_files() {
        let types = |kind: FileKind| kind.mime_types();
        assert_eq!(types(FileKind::Heightmap), ["image/png", "image/tiff"]);
        assert!(types(FileKind::LayerImage).contains(&"image/vnd.adobe.photoshop"));
        assert!(types(FileKind::GeoJson).contains(&"application/geo+json"));
        assert_eq!(types(FileKind::RampImage), ["image/png", "image/jpeg"]);
        assert_eq!(types(FileKind::Symbol), ["image/svg+xml"]);
        assert!(FileKind::Heightmap.accepts(Path::new("a.TIF")));
        assert!(!FileKind::Symbol.accepts(Path::new("a.png")));
    }

    #[test]
    fn the_name_of_a_copy_has_no_folder_and_has_an_extension() {
        let name = |name, mime| import_name(Some(name), Some(mime));
        assert_eq!(name("Terra.png", "image/png"), "Terra.png");
        assert_eq!(name("../../files/x.png", "image/png"), "x.png");
        assert_eq!(name("..", "image/png"), "file.png");
        assert_eq!(name("Terra", "image/tiff"), "Terra.tif");
        assert_eq!(name("v1.2", "application/geo+json"), "v1.2.json");
        assert_eq!(name("notes.txt", UNKNOWN), "notes.txt");
        assert_eq!(import_name(None, None), "file");
    }

    #[test]
    fn an_export_has_the_type_of_its_extension() {
        let mime = |name: &str| export_mime_type(Path::new(name));
        assert_eq!(mime("a.pdf"), "application/pdf");
        assert_eq!(mime("a.svg"), "image/svg+xml");
        assert_eq!(mime("a.png"), "image/png");
        assert_eq!(mime("a.tif"), "image/tiff");
        assert_eq!(mime("a.r16"), "application/octet-stream");
    }
}
