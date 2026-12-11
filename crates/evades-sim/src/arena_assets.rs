//! Static legacy-protocol entities imported from authored and historical maps.
//! Item spawners use the same map coordinates as static assets.
use crate::{
    movement::MovementRect,
    proto::{Entity, entity_type, texture_type},
    regions::AreaDefinition,
};
use serde_json::Value;

pub(crate) fn decode(
    area: &AreaDefinition,
    asset: &Value,
    id: i32,
) -> Result<(Entity, Option<MovementRect>), String> {
    let (kind, properties, rect) = if let Some(components) = asset["components"].as_object() {
        if components.len() != 1 {
            return Err("unsupported combined map asset".into());
        }
        let (kind, properties) = components.iter().next().ok_or("empty map asset")?;
        let rect: [f64; 4] =
            serde_json::from_value(asset["rect"].clone()).map_err(|_| "invalid asset rectangle")?;
        (kind.as_str(), properties, rect)
    } else {
        let num = |key: &str| {
            asset[key]
                .as_f64()
                .ok_or_else(|| format!("missing asset {key}"))
        };
        (
            asset["type"].as_str().ok_or("unknown map asset")?,
            asset,
            [
                area.origin[0] + num("x")?,
                area.origin[1] + num("y")?,
                asset["width"].as_f64().unwrap_or(0.),
                asset["height"].as_f64().unwrap_or(0.),
            ],
        )
    };
    let [x, y, w, h] = rect;
    if !rect
        .iter()
        .all(|v| v.is_finite() && v.abs() <= i32::MAX as f64)
        || w < 0.
        || h < 0.
    {
        return Err("invalid map asset geometry".into());
    }
    let mut e = Entity::default();
    e.id = id;
    e.x = x as f32;
    e.y = y as f32;
    e.width = w as f32;
    e.height = h as f32;
    for f in [
        Entity::FIELD_ID,
        Entity::FIELD_ENTITY_TYPE,
        Entity::FIELD_X,
        Entity::FIELD_Y,
        Entity::FIELD_WIDTH,
        Entity::FIELD_HEIGHT,
    ] {
        e.set(f);
    }
    let wall = match kind {
        "WallAsset" | "wall" => {
            if w <= 0. || h <= 0. {
                return Err("empty wall".into());
            }
            e.entity_type = entity_type::WALL;
            let texture = properties["texture_name"]
                .as_str()
                .or_else(|| properties["texture"].as_str())
                .unwrap_or("");
            e.texture = match texture.to_ascii_lowercase().as_str() {
                "" | "normal" => texture_type::NORMAL_TEXTURE,
                "ice" => texture_type::ICE_TEXTURE,
                "leaves" => texture_type::LEAVES_TEXTURE,
                "wooden" => texture_type::WOODEN_TEXTURE,
                "baguette" => texture_type::BAGUETTE_TEXTURE,
                "electricfield" => texture_type::ELECTRIC_FIELD_TEXTURE,
                _ => return Err(format!("unsupported wall texture: {texture}")),
            };
            e.set(Entity::FIELD_TEXTURE);
            Some(MovementRect {
                x,
                y,
                width: w,
                height: h,
            })
        }
        "TorchAsset" | "torch" => {
            e.entity_type = entity_type::TORCH;
            e.radius = 16.;
            e.set(Entity::FIELD_RADIUS);
            e.image_name = if properties["upside_down"].as_bool().unwrap_or(false) {
                "torch_upside_down"
            } else {
                "torch"
            }
            .into();
            e.set(Entity::FIELD_IMAGE_NAME);
            None
        }
        "ImageBackgroundAsset" => {
            e.entity_type = entity_type::IMAGE_BACKGROUND;
            e.image_name = properties["texture_name"]
                .as_str()
                .ok_or("missing background texture")?
                .into();
            e.set(Entity::FIELD_IMAGE_NAME);
            None
        }
        "FlashlightSpawnerAsset" | "CrystalSpawnerAsset" | "AmuletSpawnerAsset" => {
            e.entity_type = match kind {
                "FlashlightSpawnerAsset" => entity_type::FLASHLIGHT_ITEM,
                "CrystalSpawnerAsset" => entity_type::CRYSTAL_ITEM,
                _ => entity_type::AMULET_ITEM,
            };
            e.x += 16.;
            e.y += if kind == "FlashlightSpawnerAsset" {
                8.
            } else {
                16.
            };
            e.radius = 16.;
            e.width = 32.;
            e.height = if kind == "FlashlightSpawnerAsset" {
                16.
            } else {
                32.
            };
            e.image_name = match kind {
                "FlashlightSpawnerAsset" => "flashlight_item",
                "CrystalSpawnerAsset" => "crystal_item",
                _ => "amulet_item",
            }
            .into();
            e.set(Entity::FIELD_IMAGE_NAME);
            e.set(Entity::FIELD_RADIUS);
            None
        }
        "LightRegionAsset" | "light_region" => {
            e.entity_type = entity_type::LIGHT_REGION;
            None
        }
        _ => return Err(format!("unsupported map asset: {kind}")),
    };
    if let Some(alpha) = properties["alpha"].as_f64() {
        e.alpha = alpha.clamp(0., 1.) as f32;
        e.set(Entity::FIELD_ALPHA);
    }
    Ok((e, wall))
}
