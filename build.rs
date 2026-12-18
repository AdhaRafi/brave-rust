//! Zero-dependency Windows `.ico` generator & resource compiler hook for Task Manager / Explorer icon.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let Some(rc_path) = find_rc_exe() else {
        println!("cargo:warning=Windows SDK rc.exe not found; skipping brave_rust.ico & version resource embedding");
        return;
    };

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR missing"));
    let ico_path = out_dir.join("brave_rust.ico");
    let rc_file = out_dir.join("brave_rust.rc");
    let res_file = out_dir.join("brave_rust.res");

    let ico_bytes = build_ico(&[16, 32, 48, 64]);
    if let Err(err) = fs::write(&ico_path, ico_bytes) {
        println!("cargo:warning=failed writing brave_rust.ico: {err}");
        return;
    }

    // Use forward slashes in `.rc` so rc.exe parses paths cleanly on Windows.
    let ico_escaped = ico_path.to_string_lossy().replace('\\', "/");
    let rc_content = format!(
        r#"1 ICON "{ico_escaped}"

1 VERSIONINFO
FILEVERSION 0,2,0,0
PRODUCTVERSION 0,2,0,0
FILEFLAGSMASK 0x3fL
FILEFLAGS 0x0L
FILEOS 0x40004L
FILETYPE 0x1L
FILESUBTYPE 0x0L
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904B0"
        BEGIN
            VALUE "CompanyName", "AdhaRafi"
            VALUE "FileDescription", "Brave Rust"
            VALUE "FileVersion", "0.2.0.0"
            VALUE "InternalName", "brave-rust"
            VALUE "OriginalFilename", "brave-rust.exe"
            VALUE "ProductName", "Brave Rust"
            VALUE "ProductVersion", "0.2.0.0"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x0409, 1200
    END
END
"#
    );
    if let Err(err) = fs::write(&rc_file, rc_content) {
        println!("cargo:warning=failed writing brave_rust.rc: {err}");
        return;
    }

    match Command::new(&rc_path)
        .arg("/nologo")
        .arg("/fo")
        .arg(&res_file)
        .arg(&rc_file)
        .output()
    {
        Ok(out) if out.status.success() && res_file.exists() => {
            println!("cargo:rustc-link-arg-bins={}", res_file.display());
        }
        Ok(out) => {
            let stderr = String::from_utf8_lossy(&out.stderr);
            let stdout = String::from_utf8_lossy(&out.stdout);
            println!(
                "cargo:warning=rc.exe failed ({}): {} {}",
                out.status,
                stdout.trim(),
                stderr.trim()
            );
        }
        Err(err) => {
            println!("cargo:warning=failed executing rc.exe ({}): {err}", rc_path.display());
        }
    }
}

fn find_rc_exe() -> Option<PathBuf> {
    // 1. Check PATH first
    if Command::new("rc.exe").arg("/?").output().is_ok() {
        return Some(PathBuf::from("rc.exe"));
    }

    // 2. Scan standard Windows 10/11 SDK kits directory (newest version first)
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("x86") => "x86",
        Ok("aarch64") => "arm64",
        _ => "x64",
    };

    let kits_bin = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let entries = fs::read_dir(kits_bin).ok()?;
    let mut versions: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_dir())
        .collect();
    versions.sort();
    versions.reverse();

    for ver_dir in versions {
        let candidate = ver_dir.join(arch).join("rc.exe");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn build_ico(sizes: &[u32]) -> Vec<u8> {
    let mut images: Vec<(u32, Vec<u8>)> = Vec::with_capacity(sizes.len());
    for &sz in sizes {
        let rgba = rasterize_lion_icon(sz);
        images.push((sz, encode_dib_32bpp(sz, &rgba)));
    }

    let header_len = 6 + images.len() * 16;
    let total_len: usize = header_len + images.iter().map(|(_, d)| d.len()).sum::<usize>();
    let mut out = Vec::with_capacity(total_len);

    // ICONDIR
    out.extend_from_slice(&0u16.to_le_bytes()); // reserved
    out.extend_from_slice(&1u16.to_le_bytes()); // type = icon
    out.extend_from_slice(&(images.len() as u16).to_le_bytes());

    let mut offset = header_len as u32;
    for (sz, data) in &images {
        let dim = if *sz >= 256 { 0u8 } else { *sz as u8 };
        out.push(dim); // width
        out.push(dim); // height
        out.push(0); // color count
        out.push(0); // reserved
        out.extend_from_slice(&1u16.to_le_bytes()); // planes
        out.extend_from_slice(&32u16.to_le_bytes()); // bit count
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += data.len() as u32;
    }

    for (_, data) in images {
        out.extend_from_slice(&data);
    }

    out
}

fn encode_dib_32bpp(size: u32, rgba: &[u8]) -> Vec<u8> {
    let and_row_bytes = (size.div_ceil(32) * 4) as usize;
    let xor_bytes = (size * size * 4) as usize;
    let and_bytes = and_row_bytes * size as usize;
    let mut dib = Vec::with_capacity(40 + xor_bytes + and_bytes);

    // BITMAPINFOHEADER (40 bytes)
    dib.extend_from_slice(&40u32.to_le_bytes()); // biSize
    dib.extend_from_slice(&(size as i32).to_le_bytes()); // biWidth
    dib.extend_from_slice(&((size * 2) as i32).to_le_bytes()); // biHeight (XOR + AND)
    dib.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
    dib.extend_from_slice(&32u16.to_le_bytes()); // biBitCount
    dib.extend_from_slice(&0u32.to_le_bytes()); // biCompression (BI_RGB)
    dib.extend_from_slice(&((xor_bytes + and_bytes) as u32).to_le_bytes()); // biSizeImage
    dib.extend_from_slice(&[0u8; 16]); // pels/clr fields

    // XOR mask: bottom-up BGRA
    for y in (0..size).rev() {
        for x in 0..size {
            let idx = ((y * size + x) * 4) as usize;
            dib.push(rgba[idx + 2]); // B
            dib.push(rgba[idx + 1]); // G
            dib.push(rgba[idx]); // R
            dib.push(rgba[idx + 3]); // A
        }
    }

    // AND mask: bottom-up 1bpp transparency mask
    for y in (0..size).rev() {
        let mut row = vec![0u8; and_row_bytes];
        for x in 0..size {
            let idx = ((y * size + x) * 4) as usize;
            if rgba[idx + 3] < 128 {
                row[(x / 8) as usize] |= 1 << (7 - (x % 8));
            }
        }
        dib.extend_from_slice(&row);
    }

    dib
}

#[allow(clippy::approx_constant)]
fn rasterize_lion_icon(size: u32) -> Vec<u8> {
    // Geometrically identical to `crate::config::rasterize_lion_icon`.
    const MANE: &[(f32, f32)] = &[
        (0.3616, 0.0405),
        (0.6384, 0.0405),
        (0.7198, 0.1311),
        (0.7675, 0.1262),
        (0.7938, 0.1292),
        (0.8104, 0.1350),
        (0.8221, 0.1428),
        (0.8854, 0.2091),
        (0.8650, 0.2588),
        (0.8650, 0.2656),
        (0.8893, 0.3309),
        (0.8913, 0.3446),
        (0.7948, 0.7110),
        (0.7734, 0.7656),
        (0.7568, 0.7890),
        (0.7178, 0.8231),
        (0.5336, 0.9478),
        (0.5063, 0.9605),
        (0.4937, 0.9605),
        (0.4664, 0.9478),
        (0.2822, 0.8231),
        (0.2432, 0.7890),
        (0.2266, 0.7656),
        (0.2052, 0.7110),
        (0.1087, 0.3446),
        (0.1107, 0.3309),
        (0.1350, 0.2656),
        (0.1350, 0.2588),
        (0.1146, 0.2091),
        (0.1779, 0.1428),
        (0.1896, 0.1350),
        (0.2062, 0.1292),
        (0.2325, 0.1262),
        (0.2802, 0.1311),
    ];

    const CROWN_BAND: &[(f32, f32)] = &[
        (0.3616, 0.0405),
        (0.6384, 0.0405),
        (0.7198, 0.1311),
        (0.7675, 0.1262),
        (0.8104, 0.1350),
        (0.8221, 0.1428),
        (0.7600, 0.1600),
        (0.7000, 0.1915),
        (0.5000, 0.1820),
        (0.3000, 0.1915),
        (0.2400, 0.1600),
        (0.1779, 0.1428),
        (0.1896, 0.1350),
        (0.2325, 0.1262),
        (0.2802, 0.1311),
    ];

    const WHITE_FACE: &[(f32, f32)] = &[
        (0.5000, 0.1818),
        (0.5341, 0.1876),
        (0.5936, 0.2071),
        (0.6228, 0.2052),
        (0.6993, 0.1915),
        (0.7646, 0.2754),
        (0.7987, 0.3309),
        (0.8016, 0.3407),
        (0.8006, 0.3533),
        (0.7919, 0.3728),
        (0.6925, 0.4761),
        (0.6827, 0.4907),
        (0.6817, 0.5073),
        (0.6973, 0.5482),
        (0.6964, 0.5794),
        (0.6808, 0.6057),
        (0.6535, 0.6282),
        (0.6428, 0.6311),
        (0.6252, 0.6282),
        (0.5687, 0.5999),
        (0.5424, 0.5794),
        (0.5190, 0.5560),
        (0.5102, 0.5385),
        (0.5141, 0.5307),
        (0.5268, 0.5190),
        (0.5979, 0.4742),
        (0.6087, 0.4654),
        (0.6126, 0.4586),
        (0.6096, 0.4410),
        (0.5823, 0.3933),
        (0.5745, 0.3748),
        (0.5726, 0.3562),
        (0.5775, 0.3465),
        (0.5921, 0.3358),
        (0.6087, 0.3280),
        (0.7051, 0.2929),
        (0.7090, 0.2900),
        (0.7081, 0.2861),
        (0.6496, 0.2793),
        (0.6184, 0.2793),
        (0.5453, 0.2997),
        (0.5395, 0.3085),
        (0.5395, 0.3202),
        (0.5599, 0.4245),
        (0.5619, 0.4596),
        (0.5521, 0.4654),
        (0.5073, 0.4751),
        (0.4927, 0.4751),
        (0.4479, 0.4654),
        (0.4381, 0.4596),
        (0.4401, 0.4245),
        (0.4605, 0.3202),
        (0.4605, 0.3085),
        (0.4547, 0.2997),
        (0.3816, 0.2793),
        (0.3504, 0.2793),
        (0.2919, 0.2861),
        (0.2910, 0.2900),
        (0.2949, 0.2929),
        (0.3913, 0.3280),
        (0.4079, 0.3358),
        (0.4225, 0.3465),
        (0.4274, 0.3562),
        (0.4255, 0.3748),
        (0.4177, 0.3933),
        (0.3904, 0.4410),
        (0.3874, 0.4586),
        (0.3913, 0.4654),
        (0.4021, 0.4742),
        (0.4732, 0.5190),
        (0.4859, 0.5307),
        (0.4898, 0.5385),
        (0.4810, 0.5560),
        (0.4576, 0.5794),
        (0.4313, 0.5999),
        (0.3748, 0.6282),
        (0.3572, 0.6311),
        (0.3465, 0.6282),
        (0.3192, 0.6057),
        (0.3036, 0.5794),
        (0.3027, 0.5482),
        (0.3183, 0.5073),
        (0.3173, 0.4907),
        (0.3075, 0.4761),
        (0.2081, 0.3728),
        (0.1994, 0.3533),
        (0.1984, 0.3407),
        (0.2013, 0.3309),
        (0.2354, 0.2754),
        (0.3007, 0.1915),
        (0.3772, 0.2052),
        (0.4064, 0.2071),
        (0.4659, 0.1876),
    ];

    const WHITE_CHIN: &[(f32, f32)] = &[
        (0.5000, 0.6135),
        (0.5214, 0.6194),
        (0.5604, 0.6360),
        (0.6169, 0.6652),
        (0.6247, 0.6730),
        (0.6238, 0.6779),
        (0.6169, 0.6847),
        (0.5361, 0.7461),
        (0.5146, 0.7665),
        (0.5030, 0.7724),
        (0.4970, 0.7724),
        (0.4854, 0.7665),
        (0.4639, 0.7461),
        (0.3831, 0.6847),
        (0.3762, 0.6779),
        (0.3753, 0.6730),
        (0.3831, 0.6652),
        (0.4396, 0.6360),
        (0.4786, 0.6194),
    ];

    let mut rgba = vec![0u8; (size * size * 4) as usize];
    let inv = 1.0 / (size as f32);

    for py in 0..size {
        for px in 0..size {
            let mut acc_r = 0.0f32;
            let mut acc_g = 0.0f32;
            let mut acc_b = 0.0f32;
            let mut acc_a = 0.0f32;

            for sy in 0..4 {
                for sx in 0..4 {
                    let x = (px as f32 + (sx as f32 + 0.5) * 0.25) * inv;
                    let y = (py as f32 + (sy as f32 + 0.5) * 0.25) * inv;

                    if !point_in_poly(x, y, MANE) {
                        continue;
                    }

                    let (r, g, b) = if point_in_poly(x, y, WHITE_FACE)
                        || point_in_poly(x, y, WHITE_CHIN)
                    {
                        (255.0, 255.0, 255.0)
                    } else if point_in_poly(x, y, CROWN_BAND) {
                        let t = ((x - 0.22) / 0.56).clamp(0.0, 1.0);
                        (255.0, 59.0 - 22.0 * t, 30.0 - 20.0 * t)
                    } else {
                        let t = ((x - 0.34) / 0.28).clamp(0.0, 1.0);
                        (255.0, 85.0 - 53.0 * t, 0.0)
                    };

                    acc_r += r;
                    acc_g += g;
                    acc_b += b;
                    acc_a += 255.0;
                }
            }

            let idx = ((py * size + px) * 4) as usize;
            if acc_a > 0.0 {
                let samples = acc_a / 255.0;
                rgba[idx] = (acc_r / samples).round().clamp(0.0, 255.0) as u8;
                rgba[idx + 1] = (acc_g / samples).round().clamp(0.0, 255.0) as u8;
                rgba[idx + 2] = (acc_b / samples).round().clamp(0.0, 255.0) as u8;
                rgba[idx + 3] = (acc_a / 16.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }

    rgba
}

fn point_in_poly(x: f32, y: f32, poly: &[(f32, f32)]) -> bool {
    let mut inside = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (xi, yi) = poly[i];
        let (xj, yj) = poly[j];
        let intersects = ((yi > y) != (yj > y))
            && (x < (xj - xi) * (y - yi) / (yj - yi) + xi);
        if intersects {
            inside = !inside;
        }
        j = i;
    }
    inside
}
