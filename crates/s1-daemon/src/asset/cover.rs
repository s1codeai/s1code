use std::sync::Arc;

use s1_protocol::asset::{AssetLocation, AssetPurpose, AssetSubject, AssetUrlParams, PreviewKind};
use s1_protocol::remote::token_digest;
use s1_protocol::{ErrorCode, RpcError};

use super::pictures::NotMade;
use super::{Grant, Granted, TTL_MS, open};
use crate::browser::Scene;
use crate::engine::{Engine, configured_home};

pub(super) const LIMIT_BYTES: u64 = 64 * 1024 * 1024;

fn scene(kind: PreviewKind, purpose: AssetPurpose) -> Result<Scene, RpcError> {
    let dark = match purpose {
        AssetPurpose::Cover => false,
        AssetPurpose::DarkCover => true,
        AssetPurpose::View | AssetPurpose::Download | AssetPurpose::Logo => {
            return Err(ErrorCode::InvalidParams.into());
        }
    };
    match kind {
        PreviewKind::Html => Ok(Scene::Page { dark }),
        PreviewKind::Video => Ok(Scene::Video),
        PreviewKind::Image
        | PreviewKind::Audio
        | PreviewKind::Pdf
        | PreviewKind::Mermaid
        | PreviewKind::Model
        | PreviewKind::Text
        | PreviewKind::File => Err(ErrorCode::InvalidParams.into()),
    }
}

fn file_name(revision: &str, scene: Scene) -> String {
    let look = match scene {
        Scene::Page { dark: true } => "dark",
        Scene::Page { dark: false } => "light",
        Scene::Video => "video",
    };
    format!("{}.jpg", token_digest(format!("{revision}\n{look}")))
}

impl Engine {
    pub(crate) async fn asset_cover(
        self: &Arc<Self>,
        params: AssetUrlParams,
    ) -> Result<AssetLocation, RpcError> {
        let purpose = params.purpose;
        if let AssetSubject::Source { thread_id, url } = &params.subject {
            return self.source_picture(thread_id, url, purpose).await;
        }
        let source = self
            .granted(AssetUrlParams {
                purpose: AssetPurpose::View,
                ..params
            })
            .await?;
        let scene = scene(source.kind, purpose)?;
        let revision = source.revision.clone();
        let name = file_name(&revision, scene);
        let home = self.home();
        let home = configured_home(&home).ok_or(ErrorCode::NotFound)?;
        let draw = self.draw_cover(source, scene);
        let path = self.assets.covers.kept(home, &name, draw).await?;
        let cover = open(&path).map_err(RpcError::internal)?;
        self.asset_location(Granted {
            size_bytes: cover.metadata.len(),
            grant: Grant {
                path,
                identity: cover.identity,
                expires_at: self.clock().now_ms() + TTL_MS,
                name,
                mime: "image/jpeg".into(),
                download: false,
                dependencies: false,
            },
            kind: PreviewKind::Image,
            revision,
        })
        .await
    }

    async fn draw_cover(
        self: &Arc<Self>,
        source: Granted,
        scene: Scene,
    ) -> Result<Vec<u8>, NotMade> {
        let page = self.asset_location(source).await.map_err(NotMade::Now)?;
        let browser = self.settings().browser;
        let taken = self
            .browsers
            .picture(&browser, &self.home(), &page.url, scene)
            .await;
        taken.map_err(|error| {
            tracing::info!(%error, ?scene, "no cover for this file");
            if matches!(
                error.code,
                ErrorCode::BrowserFailed | ErrorCode::BrowserTimeout
            ) {
                NotMade::Never(error)
            } else {
                NotMade::Now(error)
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn a_cover_belongs_to_one_version_of_a_file_and_one_look() {
        let light = Scene::Page { dark: false };
        let names = [
            file_name("1", light),
            file_name("2", light),
            file_name("1", Scene::Page { dark: true }),
            file_name("1", Scene::Video),
        ];
        assert_eq!(HashSet::from(names.clone()).len(), names.len());
        assert_eq!(names[0], file_name("1", light));
        assert!(scene(PreviewKind::Image, AssetPurpose::Cover).is_err());
        assert!(scene(PreviewKind::Html, AssetPurpose::View).is_err());
    }
}
