//! An HDR monitor's light as ordinary colours on the graphics card, for recordings: the
//! curve of `kabuk_snip::tone`, pixel by pixel.

use windows::core::{s, PCSTR};
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::{ID3DBlob, D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};

use crate::capture::Device;

/// One triangle that covers everything, and the curve. The numbers are those of
/// `kabuk_snip::tone`; the test below holds the two together.
const SHADER: &str = "
Texture2D<float4> light : register(t0);
cbuffer About : register(b0) { float white; float shoulder; float2 unused; };

float4 corner(uint i : SV_VertexID) : SV_Position {
    return float4(i == 1 ? 3 : -1, i == 2 ? -3 : 1, 0, 1);
}

float4 ordinary(float4 at : SV_Position) : SV_Target {
    float3 c = light.Load(int3(at.xy, 0)).rgb / white;
    float top = max(c.r, max(c.g, c.b));
    if (top > shoulder) {
        float room = 1 - shoulder;
        c *= (shoulder + room * (1 - exp(-(top - shoulder) / room))) / top;
    }
    c = saturate(c);
    float3 s = c <= 0.0031308 ? c * 12.92 : 1.055 * pow(max(c, 1e-6), 1 / 2.4) - 0.055;
    return float4(s, 1);
}
";

pub(crate) struct Toner {
    corner: ID3D11VertexShader,
    ordinary: ID3D11PixelShader,
    about: ID3D11Buffer,
}

fn compiled(entry: PCSTR, target: PCSTR) -> windows::core::Result<Vec<u8>> {
    let (mut code, mut said): (Option<ID3DBlob>, Option<ID3DBlob>) = (None, None);
    // SAFETY: (whole block) our own source text; the blob is read within its own length.
    unsafe {
        D3DCompile(
            SHADER.as_ptr().cast(),
            SHADER.len(),
            PCSTR::null(),
            None,
            None,
            entry,
            target,
            0,
            0,
            &mut code,
            Some(&mut said),
        )?;
        let code = code.ok_or_else(windows::core::Error::empty)?;
        Ok(std::slice::from_raw_parts(code.GetBufferPointer().cast::<u8>(), code.GetBufferSize()).to_vec())
    }
}

impl Toner {
    /// Ordinary white stands at `white` × 80 nits.
    pub(crate) fn new(device: &Device, white: f32) -> windows::core::Result<Toner> {
        let (corner_code, ordinary_code) = (
            compiled(s!("corner"), s!("vs_5_0"))?,
            compiled(s!("ordinary"), s!("ps_5_0"))?,
        );
        let numbers = [white.max(f32::MIN_POSITIVE), kabuk_snip::tone::SHOULDER, 0.0, 0.0];
        let desc = D3D11_BUFFER_DESC {
            ByteWidth: std::mem::size_of_val(&numbers) as u32,
            Usage: D3D11_USAGE_IMMUTABLE,
            BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
            ..Default::default()
        };
        let data = D3D11_SUBRESOURCE_DATA {
            pSysMem: numbers.as_ptr().cast(),
            ..Default::default()
        };
        let (mut corner, mut ordinary, mut about) = (None, None, None);
        // SAFETY: (whole block) creation calls on our device with valid out pointers; the
        // numbers are copied.
        unsafe {
            device.d3d.CreateVertexShader(&corner_code, None, Some(&mut corner))?;
            device
                .d3d
                .CreatePixelShader(&ordinary_code, None, Some(&mut ordinary))?;
            device.d3d.CreateBuffer(&desc, Some(&data), Some(&mut about))?;
        }
        corner
            .zip(ordinary)
            .zip(about)
            .map(|((corner, ordinary), about)| Toner {
                corner,
                ordinary,
                about,
            })
            .ok_or_else(windows::core::Error::empty)
    }

    /// `light` (half floats) as a texture of ordinary colours, equally large.
    pub(crate) fn ordinary(&self, device: &Device, light: &ID3D11Texture2D) -> windows::core::Result<ID3D11Texture2D> {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: (whole block) views of the two textures, used for one draw on our own
        // context and taken off it again.
        unsafe {
            light.GetDesc(&mut desc);
            let desc = D3D11_TEXTURE2D_DESC {
                Width: desc.Width,
                Height: desc.Height,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
                ..Default::default()
            };
            let (mut out, mut from, mut to) = (None, None, None);
            device.d3d.CreateTexture2D(&desc, None, Some(&mut out))?;
            let out: ID3D11Texture2D = out.ok_or_else(windows::core::Error::empty)?;
            device.d3d.CreateShaderResourceView(light, None, Some(&mut from))?;
            device.d3d.CreateRenderTargetView(&out, None, Some(&mut to))?;
            let c = &device.context;
            c.IASetInputLayout(None);
            c.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            c.VSSetShader(&self.corner, None);
            c.PSSetShader(&self.ordinary, None);
            c.PSSetConstantBuffers(0, Some(&[Some(self.about.clone())]));
            c.PSSetShaderResources(0, Some(&[from]));
            c.RSSetViewports(Some(&[D3D11_VIEWPORT {
                Width: desc.Width as f32,
                Height: desc.Height as f32,
                MaxDepth: 1.0,
                ..Default::default()
            }]));
            c.OMSetRenderTargets(Some(&[to]), None);
            c.Draw(3, 0);
            c.OMSetRenderTargets(None, None);
            c.PSSetShaderResources(0, Some(&[None]));
            Ok(out)
        }
    }
}

#[cfg(test)]
mod tests {
    //! Edge cases: black, ordinary white, light above it, a colour outside sRGB, the
    //! corners of the picture.
    use super::*;
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R16G16B16A16_FLOAT;

    #[test]
    fn the_card_makes_the_colours_the_curve_makes() {
        const ONE: u16 = 0x3c00;
        let light: Vec<[u16; 4]> = [0, 0x1000, 0x3000, 0x3800, 0x3b00, ONE, 0x4000, 0x4500, 0x4900]
            .iter()
            .flat_map(|&v| [[v, v, v, ONE], [v, 0x3800, 0, ONE], [0xc000, v, 0x3400, ONE]])
            .chain([[ONE, 0, 0, ONE]])
            .collect();
        let (w, h) = (7, 4);
        assert_eq!(light.len(), w * h);
        let device = Device::new().unwrap();
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w as u32,
            Height: h as u32,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_R16G16B16A16_FLOAT,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            ..Default::default()
        };
        let data = D3D11_SUBRESOURCE_DATA {
            pSysMem: light.as_ptr().cast(),
            SysMemPitch: (w * 8) as u32,
            ..Default::default()
        };
        let mut texture = None;
        // SAFETY: a creation call that copies our pixels, laid out as described.
        unsafe { device.d3d.CreateTexture2D(&desc, Some(&data), Some(&mut texture)) }.unwrap();
        for white in [1.0, 2.5] {
            let out = Toner::new(&device, white)
                .and_then(|t| t.ordinary(&device, &texture.clone().unwrap()))
                .unwrap();
            let expected = kabuk_snip::tone::to_picture(w as u32, h as u32, &light, white).unwrap();
            let made: Vec<u8> = device
                .mapped(&out, |rows, pitch| {
                    (0..h).flat_map(|y| rows[y * pitch..][..w * 4].to_vec()).collect()
                })
                .unwrap();
            for (i, (a, b)) in made.iter().zip(&expected.px).enumerate() {
                assert!(a.abs_diff(*b) <= 1, "{white}: byte {i} is {a}, not {b}");
            }
        }
    }
}
