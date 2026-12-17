//! Icon sets from npm packages. Each package's tarball must match the SHA-512 that
//! the npm registry lists for its pinned version, and is kept for offline use.

use std::io::Read;
use std::path::Path;

use anyhow::{Context, Result, anyhow, bail};
use sha2::{Digest, Sha512};

/// An npm package at a pinned version.
#[derive(Debug, PartialEq)]
pub struct Package {
    /// Name, as in `@material-symbols/svg-700`.
    pub name: &'static str,
    /// Version.
    pub version: &'static str,
    /// SHA-512 of the tarball in hex, from the registry's `dist.integrity`.
    pub sha512: &'static str,
}

/// The packages icons come from.
#[rustfmt::skip]
const PACKAGES: &[Package] = &[
    Package { name: "@material-symbols/svg-100", version: "0.50.0", sha512: "ba9a0f3706b82041e27ab321e75e496140da49c346a693361f0c7b4db93eed281d4d47a7c838cc55976bd82a9dc2d0100ec1e2a534eebc991646b7028fb5b0d4" },
    Package { name: "@material-symbols/svg-200", version: "0.50.0", sha512: "0b82d3dad1c7f2318dd7a9e9c5faf143ff455842790dfcd3a361006ac2d4947dd4b44348c07c00f554b1bcf81e15510463c214458f1546d42ea23394fc074373" },
    Package { name: "@material-symbols/svg-300", version: "0.50.0", sha512: "1cced67a9f54c8e25982eec9a69eea724bdaa0f629d22b47e689d72ad499fd949d4685be4918107b1667fd9249beab19bd065e03a07f6090c7dd65e15899f99d" },
    Package { name: "@material-symbols/svg-400", version: "0.50.0", sha512: "3f410ba177612eb4e8f632bbf3d6b7df87a31f1bb043075fb1e47d57abe8de8803061e4a4c7c3f18b2c8fdfe659e0319fdfca7db342ec7a8c6384827915dfd27" },
    Package { name: "@material-symbols/svg-500", version: "0.50.0", sha512: "bb1fa87ab4e2fbf4997358ce0fae696b68bfa2d9fca0ece8eccde9fb7ac10672d8aed2f4a916604eee2c656f888c99b796c0c1c5647f1c0f5fde08188d4d8e72" },
    Package { name: "@material-symbols/svg-600", version: "0.50.0", sha512: "643a25ab2733a9ea42ad4d21c6ae248f8834aacdc6067613b8506ca7ebd65428d06c90b519cd3a196be2bbc26217d704d03160900948cd19c8079fbff1816654" },
    Package { name: "@material-symbols/svg-700", version: "0.50.0", sha512: "2524a027bb74afbd7fbe287363ba8fe3acb0da237bd7abd1c742a9bf600aba88ddeb48026bcb58dbdf9b3b6a4799b99f1920ef3790be2f7259a1f2e7848c529c" },
    Package { name: "@phosphor-icons/core", version: "2.1.1", sha512: "bf8011beb8a9e2a042226384e6b98f53294e10ae228840fd6722a372fcee7b3a8c6a24404821ca71122ebefc4bfedc2f2e991f9c438308e269e5d3387998a5c5" },
];

/// Largest tarball peelbit downloads.
const MAX_TARBALL: u64 = 64 << 20;

/// Finds a pinned package by name.
///
/// # Arguments
///
/// * `name` - The package name.
pub fn package(name: &str) -> Option<&'static Package> {
    PACKAGES.iter().find(|p| p.name == name)
}

impl Package {
    /// Returns a name safe for a folder, with the version: `material-symbols-svg-700-0.50.0`.
    fn stem(&self) -> String {
        let name = self.name.trim_start_matches('@').replace('/', "-");
        format!("{name}-{}", self.version)
    }

    /// Returns the tarball's address on the npm registry.
    fn url(&self) -> String {
        let base = self.name.rsplit('/').next().unwrap_or(self.name);
        format!(
            "https://registry.npmjs.org/{}/-/{base}-{}.tgz",
            self.name, self.version
        )
    }

    /// Whether data is the pinned tarball.
    ///
    /// # Arguments
    ///
    /// * `data` - The tarball's bytes.
    fn matches(&self, data: &[u8]) -> bool {
        let hex: String = Sha512::digest(data)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        hex == self.sha512
    }

    /// Reads a file from the package. A file read before comes from the cache;
    /// others come from the tarball, which is downloaded on first use.
    ///
    /// Returns None if the package has no such file.
    ///
    /// # Arguments
    ///
    /// * `path` - The file's path inside the package, as in `rounded/home.svg`.
    /// * `cache` - The cache folder.
    ///
    /// # Errors
    ///
    /// If the download fails, the tarball does not match its SHA-512, or the cache
    /// cannot be written.
    pub fn read(&self, path: &str, cache: &Path) -> Result<Option<Vec<u8>>> {
        let cached = cache.join(self.stem()).join(path);
        if let Ok(data) = std::fs::read(&cached) {
            return Ok(Some(data));
        }
        let want = format!("package/{path}");
        let mut found = None;
        walk(&self.tarball(cache)?, |name, data| {
            if name == want {
                found = Some(data.to_vec());
            }
        })?;
        if let Some(data) = &found {
            let dir = cached.parent().unwrap_or(cache);
            std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
            std::fs::write(&cached, data)?;
        }
        Ok(found)
    }

    /// Lists the files in one folder of the package.
    ///
    /// # Arguments
    ///
    /// * `dir` - The folder inside the package, as in `rounded`.
    /// * `cache` - The cache folder.
    ///
    /// # Errors
    ///
    /// As for [`Package::read`].
    pub fn list(&self, dir: &str, cache: &Path) -> Result<Vec<String>> {
        let prefix = format!("package/{dir}/");
        let mut names = Vec::new();
        walk(&self.tarball(cache)?, |name, _| {
            if let Some(file) = name.strip_prefix(&prefix)
                && !file.contains('/')
            {
                names.push(file.to_string());
            }
        })?;
        Ok(names)
    }

    /// Returns the tarball from the cache, or downloads it into the cache.
    ///
    /// # Arguments
    ///
    /// * `cache` - The cache folder.
    ///
    /// # Errors
    ///
    /// If the download fails, does not match the pinned SHA-512, or cannot be saved.
    fn tarball(&self, cache: &Path) -> Result<Vec<u8>> {
        let path = cache.join("npm").join(format!("{}.tgz", self.stem()));
        if let Ok(data) = std::fs::read(&path)
            && self.matches(&data)
        {
            return Ok(data);
        }
        let what = format!("{}@{}", self.name, self.version);
        let data = ureq::get(&self.url())
            .call()
            .and_then(|mut res| {
                res.body_mut()
                    .with_config()
                    .limit(MAX_TARBALL)
                    .read_to_vec()
            })
            .with_context(|| format!("downloading {what} from the npm registry"))?;
        if !self.matches(&data) {
            bail!("{what} from the npm registry does not match its pinned SHA-512");
        }
        let dir = path.parent().unwrap_or(cache);
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        // Written aside and renamed, so a cut-off write never looks like a tarball.
        let part = path.with_extension(format!("{}.part", std::process::id()));
        std::fs::write(&part, &data)?;
        std::fs::rename(&part, &path)?;
        Ok(data)
    }
}

/// Calls `f` with the path and contents of each regular file in a gzipped tar.
///
/// Reads the ustar format that npm writes, with paths of up to 255 bytes.
///
/// # Arguments
///
/// * `tgz` - The archive.
/// * `f` - Called once per file.
///
/// # Errors
///
/// If the archive is not gzip, or a header is malformed.
fn walk(tgz: &[u8], mut f: impl FnMut(&str, &[u8])) -> Result<()> {
    let mut tar = Vec::new();
    flate2::read::GzDecoder::new(tgz).read_to_end(&mut tar)?;
    let bad = || anyhow!("malformed tarball");
    let text = |field: &[u8]| {
        let end = field.iter().position(|&b| b == 0).unwrap_or(field.len());
        String::from_utf8_lossy(&field[..end]).into_owned()
    };
    let mut at = 0;
    while let Some(header) = tar.get(at..at + 512) {
        if header.iter().all(|&b| b == 0) {
            break;
        }
        let size = text(&header[124..136]);
        let size = usize::from_str_radix(size.trim(), 8).map_err(|_| bad())?;
        let start = at + 512;
        let data = tar.get(start..start + size).ok_or_else(bad)?;
        // Type 0, or NUL from old tar writers, is a regular file.
        if matches!(header[156], b'0' | 0) {
            let (name, prefix) = (text(&header[..100]), text(&header[345..500]));
            let path = match prefix.is_empty() {
                true => name,
                false => format!("{prefix}/{name}"),
            };
            f(&path, data);
        }
        at = start + size.div_ceil(512) * 512;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a tar header for a regular file.
    ///
    /// # Arguments
    ///
    /// * `path` - The file's path.
    /// * `size` - Its size in bytes.
    fn header(path: &str, size: usize) -> Vec<u8> {
        let mut h = vec![0u8; 512];
        let (prefix, name) = match path.len() > 100 {
            true => path.rsplit_once('/').unwrap(),
            false => ("", path),
        };
        h[..name.len()].copy_from_slice(name.as_bytes());
        h[345..345 + prefix.len()].copy_from_slice(prefix.as_bytes());
        h[124..135].copy_from_slice(format!("{size:011o}").as_bytes());
        h[156] = b'0';
        h
    }

    /// Builds a gzipped tar of the given files.
    ///
    /// # Arguments
    ///
    /// * `files` - Paths and contents.
    fn tgz(files: &[(&str, &[u8])]) -> Vec<u8> {
        use std::io::Write;
        let mut tar = Vec::new();
        for (path, data) in files {
            tar.extend(header(path, data.len()));
            tar.extend(*data);
            tar.resize(tar.len().div_ceil(512) * 512, 0);
        }
        tar.extend([0; 1024]);
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        gz.write_all(&tar).unwrap();
        gz.finish().unwrap()
    }

    #[test]
    fn tarballs_are_walked() {
        let long = format!("package/{}/x.svg", "d".repeat(120));
        let archive = tgz(&[
            ("package/a/home.svg", b"<svg/>"),
            ("package/a/b/deep.svg", b""),
            (&long, b"long"),
        ]);
        let mut seen = Vec::new();
        walk(&archive, |path, data| {
            seen.push((path.to_string(), data.len()))
        })
        .unwrap();
        assert_eq!(
            seen,
            [
                ("package/a/home.svg".to_string(), 6),
                ("package/a/b/deep.svg".to_string(), 0),
                (long, 4)
            ]
        );
        assert!(walk(b"not gzip", |_, _| {}).is_err());
    }

    #[test]
    fn cached_tarballs_are_checked() {
        let cache = std::env::temp_dir().join(format!("peelbit-npm-{}", std::process::id()));
        let archive = tgz(&[("package/rounded/home.svg", b"<svg/>")]);
        let hex: String = Sha512::digest(&archive)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let pkg = Package {
            name: "@test/icons",
            version: "1.0.0",
            sha512: Box::leak(hex.into_boxed_str()),
        };
        let tarball = cache.join("npm/test-icons-1.0.0.tgz");
        std::fs::create_dir_all(tarball.parent().unwrap()).unwrap();
        std::fs::write(&tarball, &archive).unwrap();
        assert_eq!(
            pkg.read("rounded/home.svg", &cache).unwrap().as_deref(),
            Some(&b"<svg/>"[..])
        );
        assert!(cache.join("test-icons-1.0.0/rounded/home.svg").is_file());
        assert_eq!(pkg.read("rounded/away.svg", &cache).unwrap(), None);
        assert_eq!(pkg.list("rounded", &cache).unwrap(), ["home.svg"]);
        assert_eq!(
            pkg.url(),
            "https://registry.npmjs.org/@test/icons/-/icons-1.0.0.tgz"
        );
        assert!(!pkg.matches(b"tampered"));
        std::fs::remove_dir_all(&cache).unwrap();
    }
}
