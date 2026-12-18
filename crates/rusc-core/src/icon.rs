//! Ícone do Rusc Downloader desenhado em código (sem arquivos de imagem):
//! um quadrado arredondado azul com uma seta branca para baixo sobre uma
//! barra. Usado na bandeja do sistema.

/// Cor de fundo (RGB).
const BACKGROUND: [u8; 3] = [0x1F, 0x6F, 0xEB];
/// Subamostras por eixo para suavizar as bordas.
const SS: u32 = 4;

/// Pixels RGBA (`size * size * 4` bytes, linha a linha, de cima para baixo).
pub fn rgba(size: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    let n = (SS * SS) as f32;
    for y in 0..size {
        for x in 0..size {
            let (mut bg, mut fg) = (0u32, 0u32);
            for sy in 0..SS {
                for sx in 0..SS {
                    // Coordenadas normalizadas em [0, 1).
                    let u = (x as f32 + (sx as f32 + 0.5) / SS as f32) / size as f32;
                    let v = (y as f32 + (sy as f32 + 0.5) / SS as f32) / size as f32;
                    if in_rounded_square(u, v) {
                        bg += 1;
                        if in_arrow(u, v) {
                            fg += 1;
                        }
                    }
                }
            }
            let alpha = bg as f32 / n;
            let white = if bg == 0 { 0.0 } else { fg as f32 / bg as f32 };
            for c in BACKGROUND {
                out.push((c as f32 + (255.0 - c as f32) * white).round() as u8);
            }
            out.push((alpha * 255.0).round() as u8);
        }
    }
    out
}

fn in_rounded_square(u: f32, v: f32) -> bool {
    const R: f32 = 0.22;
    let dx = (u - 0.5).abs() - (0.5 - R);
    let dy = (v - 0.5).abs() - (0.5 - R);
    if dx <= 0.0 || dy <= 0.0 {
        return dx <= R && dy <= R;
    }
    dx * dx + dy * dy <= R * R
}

fn in_arrow(u: f32, v: f32) -> bool {
    let shaft = (u - 0.5).abs() <= 0.085 && (0.17..=0.52).contains(&v);
    // Ponta: triângulo com base em v=0.42 e vértice em v=0.70.
    let head = (0.42..=0.70).contains(&v) && (u - 0.5).abs() <= (0.70 - v) * (0.25 / 0.28);
    let bar = (0.22..=0.78).contains(&u) && (0.77..=0.85).contains(&v);
    shaft || head || bar
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_and_shape() {
        let px = rgba(32);
        assert_eq!(px.len(), 32 * 32 * 4);
        let at = |x: usize, y: usize| &px[(y * 32 + x) * 4..(y * 32 + x) * 4 + 4];
        assert_eq!(at(0, 0)[3], 0, "canto transparente");
        assert_eq!(at(16, 8), [255, 255, 255, 255], "seta branca no centro");
        assert_eq!(
            at(4, 16),
            [BACKGROUND[0], BACKGROUND[1], BACKGROUND[2], 255]
        );
    }
}
