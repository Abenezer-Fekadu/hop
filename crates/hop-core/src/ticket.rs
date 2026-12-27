use iroh::EndpointAddr;

use crate::error::{HopError, Result};

const PREFIX: &str = "hop1";

/// A Hop code: the device's public key plus where to find it. It carries no
/// secret. Whoever scans it knows exactly which key they are talking to, which
/// is why sending to a code skips the number check.
pub fn encode(addr: &EndpointAddr) -> String {
    let json = serde_json::to_vec(addr).expect("address serialises");
    format!("{PREFIX}{}", data_encoding::BASE64URL_NOPAD.encode(&json))
}

pub fn decode(text: &str) -> Result<EndpointAddr> {
    let body = text
        .trim()
        .strip_prefix(PREFIX)
        .ok_or(HopError::BadTicket)?;
    let json = data_encoding::BASE64URL_NOPAD
        .decode(body.as_bytes())
        .map_err(|_| HopError::BadTicket)?;
    serde_json::from_slice(&json).map_err(|_| HopError::BadTicket)
}

pub fn qr_svg(text: &str) -> Result<String> {
    use qrcode::{EcLevel, QrCode, render::svg};
    let code =
        QrCode::with_error_correction_level(text, EcLevel::L).map_err(|_| HopError::BadTicket)?;
    Ok(code
        .render::<svg::Color>()
        .min_dimensions(240, 240)
        .quiet_zone(true)
        .build())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_rejects_junk() {
        let addr = EndpointAddr::new(iroh::SecretKey::generate().public())
            .with_ip_addr("192.168.1.4:5000".parse().unwrap());
        let code = encode(&addr);
        assert_eq!(decode(&format!(" {code}\n")).unwrap(), addr);
        assert!(qr_svg(&code).unwrap().contains("<svg"));
        for bad in ["", "hop1", "hop1!!", "http://x", &code[..code.len() - 5]] {
            assert!(decode(bad).is_err(), "{bad}");
        }
    }
}
