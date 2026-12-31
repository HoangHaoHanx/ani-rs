pub mod avs;

use crate::error::CoreResult;
use crate::models::{AnimeDetail, AnimeItem, StreamSource};
use std::future::Future;
use std::pin::Pin;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Debug, Clone)]
pub struct ProviderHome {
    pub banner: Vec<AnimeItem>,
    pub recent: Vec<AnimeItem>,
    pub trending: Vec<AnimeItem>,
}

pub trait Provider: Send + Sync {
    fn id(&self) -> &'static str;
    fn name(&self) -> &'static str;

    fn fetch_home<'a>(&'a self, base_url: &'a str) -> BoxFuture<'a, CoreResult<ProviderHome>>;

    fn search<'a>(
        &'a self,
        base_url: &'a str,
        query: &'a str,
        page: u32,
    ) -> BoxFuture<'a, CoreResult<Vec<AnimeItem>>>;

    fn fetch_detail<'a>(
        &'a self,
        base_url: &'a str,
        anime_id: &'a str,
    ) -> BoxFuture<'a, CoreResult<AnimeDetail>>;

    fn fetch_stream<'a>(
        &'a self,
        base_url: &'a str,
        ep_id: &'a str,
        server_id: Option<&'a str>,
    ) -> BoxFuture<'a, CoreResult<StreamSource>>;
}
