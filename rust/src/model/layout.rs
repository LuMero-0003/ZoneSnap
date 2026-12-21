use super::geometry::RectD;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Layout {
    #[serde(deserialize_with = "super::settings::null_as_default")]
    pub id: String,
    #[serde(deserialize_with = "super::settings::null_as_default")]
    pub name: String,
    #[serde(deserialize_with = "super::settings::null_as_default")]
    pub zones: Vec<RectD>,
}

pub const BUILTIN_ID_PREFIX: &str = "builtin-";

pub fn builtin_layouts() -> Vec<Layout> {
    let layout = |id: &str, name: &str, zones: Vec<RectD>| Layout { id: id.into(), name: name.into(), zones };
    vec![
        layout("builtin-2col", "2분할", columns(2)),
        layout("builtin-3col", "3분할", columns(3)),
        layout(
            "builtin-wide-left",
            "좌 넓게 + 우 2단",
            vec![RectD::new(0.0, 0.0, 0.6, 1.0), RectD::new(0.6, 0.0, 0.4, 0.5), RectD::new(0.6, 0.5, 0.4, 0.5)],
        ),
        layout(
            "builtin-2x2",
            "2x2",
            vec![
                RectD::new(0.0, 0.0, 0.5, 0.5),
                RectD::new(0.5, 0.0, 0.5, 0.5),
                RectD::new(0.0, 0.5, 0.5, 0.5),
                RectD::new(0.5, 0.5, 0.5, 0.5),
            ],
        ),
    ]
}

fn columns(n: usize) -> Vec<RectD> {
    (0..n)
        .map(|i| {
            let (left, right) = (i as f64 / n as f64, (i + 1) as f64 / n as f64);
            RectD::new(left, 0.0, right - left, 1.0)
        })
        .collect()
}
