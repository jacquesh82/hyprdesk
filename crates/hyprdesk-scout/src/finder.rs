//! Lecture du contenu d'un onglet, recherches comprises.
//!
//! Une recherche demande d'abord l'index de hyprdesk, dont la réponse
//! s'affiche aussitôt. Le disque prend la suite si l'index ne trouve rien,
//! ne répond pas, ou donne des chemins disparus : dans ce cas depuis
//! l'ancien emplacement, en remontant ([`fs::search_from`]).

use crate::{
    fs::{self, Cancel, Listing, TagSearch},
    model::{Place, Sort},
    plugins::{self, IndexHits, SearchBackend},
};
use iced::futures::{SinkExt, Stream, channel::mpsc::Sender};
use std::{path::PathBuf, sync::Arc};

pub struct Request {
    pub place: Place,
    pub hidden: bool,
    pub sort: Sort,
    pub descending: bool,
    pub cancel: Cancel,
    pub tags: Option<TagSearch>,
    /// Le plugin d'index est activé.
    pub index: bool,
    pub socket: Option<PathBuf>,
}

type Answer = Result<Listing, String>;

pub fn load(
    pool: Arc<tokio::sync::Semaphore>,
    request: Request,
) -> impl Stream<Item = Answer> + use<> {
    iced::stream::channel(2, async move |mut output| {
        let result = match pool.acquire().await {
            Ok(_permit) => run(request, &mut output).await,
            Err(error) => Err(error.to_string()),
        };
        let _ = output.send(result).await;
    })
}

async fn run(request: Request, output: &mut Sender<Answer>) -> Answer {
    let Request {
        place,
        hidden,
        sort,
        descending,
        cancel,
        tags,
        index,
        socket,
    } = request;
    let Place::Search {
        root,
        query,
        backend: SearchBackend::Indexed,
    } = &place
    else {
        return blocking(move || {
            fs::list(&place, hidden, sort, descending, &cancel, tags.as_ref())
        })
        .await;
    };
    if !index {
        return Err("Index plugin disabled / Plugin d’index désactivé".into());
    }
    fs::cancelled(&cancel).map_err(|_| "Cancelled")?;
    let (root, query) = (root.clone(), query.clone());
    // Un bout de chemin (MLG-601) : l'index cherche aussi dans les chemins ;
    // un bout ancré (`/`, `~/`, `./`) se suit directement.
    let fragment = fs::path_fragment(&query);
    let asked = match &fragment {
        Some(fragment) => (!fs::anchored(fragment)).then(|| fragment.trim_end_matches('/').into()),
        None => fs::index_needle(&query),
    };
    let answer: Option<IndexHits> = match asked {
        Some(asked) => {
            let scope = tokio::fs::canonicalize(&root)
                .await
                .map_err(|error| error.to_string())?;
            // Sans index (absent, muet, en construction) : le disque.
            plugins::query_index(&asked, socket.as_deref(), &scope)
                .await
                .ok()
        }
        None => None,
    };
    let Some(mut answer) = answer else {
        return blocking(move || {
            fs::list(&place, hidden, sort, descending, &cancel, tags.as_ref())
        })
        .await;
    };
    if let Some(fragment) = &fragment {
        answer
            .paths
            .retain(|path| fs::matches_fragment(path, fragment));
    }
    let ((mut found, stale), root, query, cancel) = {
        let words = fragment.is_none();
        blocking(move || {
            let split = fs::split_index(
                answer,
                &root,
                words.then_some(query.as_str()),
                hidden,
                sort,
                descending,
                &cancel,
            )?;
            Ok((split, root, query, cancel))
        })
        .await?
    };
    if !found.entries.is_empty() && (stale.is_empty() || fragment.is_some()) {
        return Ok(found);
    }
    if fragment.is_some() {
        return blocking(move || {
            fs::list(&place, hidden, sort, descending, &cancel, tags.as_ref())
        })
        .await;
    }
    let known = found.entries.clone();
    let capped = found.partial;
    if !known.is_empty() {
        found.more = true;
        let _ = output.send(Ok(found)).await;
    }
    blocking(move || {
        let mut listing = fs::search_from(&root, &query, &stale, known, hidden, &cancel)?;
        listing.partial |= capped;
        crate::model::sort(&mut listing.entries, sort, descending);
        Ok(listing)
    })
    .await
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|error| error.to_string())?
}
