//! Image d'écran : conversion, détection des zones modifiées (tuiles) et réapplication.
//! Seules les tuiles qui ont changé depuis l'image précédente sont envoyées.
//! Un pixel est un u32 dont les octets (little-endian) sont R, G, B, 255 : il peut être
//! envoyé tel quel à la carte graphique côté client.

pub const TILE: usize = 64;
pub const MAX_DIM: usize = 16384;

/// Convertit un tampon RGBA en pixels u32, avec sous-échantillonnage optionnel
/// (`scale` = 2 divise largeur et hauteur par 2). Réutilise `out`.
pub fn rgba_to_px(src: &[u8], sw: usize, sh: usize, scale: usize, out: &mut Vec<u32>) -> (usize, usize) {
    let scale = scale.max(1);
    let (w, h) = (sw / scale, sh / scale);
    out.clear();
    out.reserve(w * h);
    for y in 0..h {
        let row = y * scale * sw;
        for x in 0..w {
            let i = (row + x * scale) * 4;
            out.push(u32::from_le_bytes([src[i], src[i + 1], src[i + 2], 255]));
        }
    }
    (w, h)
}

/// Écrit dans `out` les tuiles de `cur` qui diffèrent de `prev` (toutes si `prev` est `None`).
/// Format d'une tuile : x, y, largeur, hauteur (u32 LE) puis les pixels ligne par ligne.
/// Renvoie le nombre de tuiles écrites.
pub fn encode_tiles(prev: Option<&[u32]>, cur: &[u32], w: usize, h: usize, out: &mut Vec<u8>) -> usize {
    out.clear();
    let mut n = 0;
    for ty in (0..h).step_by(TILE) {
        let th = TILE.min(h - ty);
        for tx in (0..w).step_by(TILE) {
            let tw = TILE.min(w - tx);
            let changed = match prev {
                None => true,
                Some(p) => (ty..ty + th).any(|y| {
                    let s = y * w + tx;
                    p[s..s + tw] != cur[s..s + tw]
                }),
            };
            if !changed {
                continue;
            }
            n += 1;
            for v in [tx, ty, tw, th] {
                out.extend_from_slice(&(v as u32).to_le_bytes());
            }
            for y in ty..ty + th {
                let s = y * w + tx;
                for px in &cur[s..s + tw] {
                    out.extend_from_slice(&px.to_le_bytes());
                }
            }
        }
    }
    n
}

/// Rectangle modifié : (x0, y0, x1, y1), bornes de fin exclues.
pub type DirtyRect = (usize, usize, usize, usize);

/// Applique des tuiles reçues sur l'image `fb` (taille `w`×`h`).
/// Renvoie le plus petit rectangle englobant les zones modifiées.
pub fn apply_tiles(fb: &mut [u32], w: usize, h: usize, data: &[u8]) -> Result<Option<DirtyRect>, String> {
    if fb.len() != w * h {
        return Err("taille d'image incohérente".into());
    }
    let mut p = 0;
    let mut dirty: Option<DirtyRect> = None;
    let rd = |p: &mut usize| -> Result<usize, String> {
        let s = data.get(*p..*p + 4).ok_or("tuile tronquée")?;
        *p += 4;
        Ok(u32::from_le_bytes(s.try_into().unwrap()) as usize)
    };
    while p < data.len() {
        let (x, y, tw, th) = (rd(&mut p)?, rd(&mut p)?, rd(&mut p)?, rd(&mut p)?);
        if tw == 0 || th == 0 || x + tw > w || y + th > h {
            return Err("tuile hors de l'image".into());
        }
        let bytes = tw * th * 4;
        let px = data.get(p..p + bytes).ok_or("pixels manquants")?;
        p += bytes;
        for row in 0..th {
            let dst = &mut fb[(y + row) * w + x..(y + row) * w + x + tw];
            let src = &px[row * tw * 4..(row + 1) * tw * 4];
            for (d, s) in dst.iter_mut().zip(src.chunks_exact(4)) {
                *d = u32::from_le_bytes(s.try_into().unwrap());
            }
        }
        dirty = Some(match dirty {
            None => (x, y, x + tw, y + th),
            Some((a, b, c, d)) => (a.min(x), b.min(y), c.max(x + tw), d.max(y + th)),
        });
    }
    Ok(dirty)
}

/// Extrait un rectangle de `fb` en octets RGBA.
pub fn extract_rgba(fb: &[u32], w: usize, r: DirtyRect) -> Vec<u8> {
    let (x0, y0, x1, y1) = r;
    let mut out = Vec::with_capacity((x1 - x0) * (y1 - y0) * 4);
    for y in y0..y1 {
        for px in &fb[y * w + x0..y * w + x1] {
            out.extend_from_slice(&px.to_le_bytes());
        }
    }
    out
}
