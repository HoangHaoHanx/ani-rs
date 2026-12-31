use ani_core::models::{
    AnimeDetail, AnimeItem, DomainStatus, HomeData, PlayableStream, ServerOption, WatchProgress,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusPane {
    List,
    Episodes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputMode {
    Normal,
    Search,
    DomainUpdate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListSource {
    Home,
    Search,
    Bookmarks,
    History,
}

pub enum AsyncEvent {
    HomeLoaded(Result<HomeData, String>),
    SearchLoaded(String, Result<Vec<AnimeItem>, String>),
    DetailLoaded(Result<AnimeDetail, String>),
    StreamReady {
        anime_id: String,
        title: String,
        poster_url: String,
        ep_id: String,
        ep_name: String,
        result: Result<PlayableStream, String>,
    },
    BookmarksLoaded(Result<Vec<AnimeItem>, String>),
    HistoryLoaded(Result<Vec<WatchProgress>, String>),
    BookmarkToggled(Result<(String, bool), String>),
    DomainUpdated(Result<DomainStatus, String>),
}

pub struct App {
    pub should_quit: bool,
    pub focus: FocusPane,
    pub input_mode: InputMode,
    pub list_source: ListSource,

    pub search_input: String,
    pub domain_input: String,

    pub items: Vec<AnimeItem>,
    pub history_items: Vec<WatchProgress>,
    pub selected_list_idx: usize,

    pub current_detail: Option<AnimeDetail>,
    pub selected_ep_idx: usize,

    pub available_servers: Vec<ServerOption>,
    pub selected_server_id: Option<String>,

    pub active_domain: String,
    pub proxy_port: u16,
    pub is_termux: bool,
    pub is_loading: bool,
    pub status_msg: String,
}

impl App {
    pub fn new(proxy_port: u16, is_termux: bool, initial_domain: String) -> Self {
        Self {
            should_quit: false,
            focus: FocusPane::List,
            input_mode: InputMode::Normal,
            list_source: ListSource::Home,
            search_input: String::new(),
            domain_input: String::new(),
            items: Vec::new(),
            history_items: Vec::new(),
            selected_list_idx: 0,
            current_detail: None,
            selected_ep_idx: 0,
            available_servers: Vec::new(),
            selected_server_id: None,
            active_domain: initial_domain,
            proxy_port,
            is_termux,
            is_loading: true,
            status_msg: "Đang tải trang chủ & dò tên miền nguồn...".to_string(),
        }
    }

    pub fn current_list_len(&self) -> usize {
        if self.list_source == ListSource::History {
            self.history_items.len()
        } else {
            self.items.len()
        }
    }

    pub fn move_down(&mut self) {
        match self.focus {
            FocusPane::List => {
                let len = self.current_list_len();
                if len > 0 {
                    self.selected_list_idx = (self.selected_list_idx + 1) % len;
                }
            }
            FocusPane::Episodes => {
                if let Some(ref detail) = self.current_detail {
                    let len = detail.episodes.len();
                    if len > 0 {
                        self.selected_ep_idx = (self.selected_ep_idx + 1) % len;
                    }
                }
            }
        }
    }

    pub fn move_up(&mut self) {
        match self.focus {
            FocusPane::List => {
                let len = self.current_list_len();
                if len > 0 {
                    self.selected_list_idx = if self.selected_list_idx == 0 {
                        len - 1
                    } else {
                        self.selected_list_idx - 1
                    };
                }
            }
            FocusPane::Episodes => {
                if let Some(ref detail) = self.current_detail {
                    let len = detail.episodes.len();
                    if len > 0 {
                        self.selected_ep_idx = if self.selected_ep_idx == 0 {
                            len - 1
                        } else {
                            self.selected_ep_idx - 1
                        };
                    }
                }
            }
        }
    }

    pub fn selected_anime_id(&self) -> Option<String> {
        if self.list_source == ListSource::History {
            self.history_items
                .get(self.selected_list_idx)
                .map(|h| h.anime_id.clone())
        } else {
            self.items.get(self.selected_list_idx).map(|i| i.id.clone())
        }
    }

    pub fn selected_anime_item(&self) -> Option<AnimeItem> {
        if let Some(ref detail) = self.current_detail {
            return Some(AnimeItem {
                id: detail.id.clone(),
                title: detail.title.clone(),
                alt_title: detail.alt_title.clone(),
                poster_url: detail.poster_url.clone(),
                latest_ep: detail.episodes.last().map(|e| e.name.clone()),
                rating: detail.rating,
                year: detail.year,
            });
        }
        self.items.get(self.selected_list_idx).cloned()
    }

    pub fn cycle_server(&mut self) -> Option<String> {
        if self.available_servers.is_empty() {
            return None;
        }
        let cur_idx = self
            .available_servers
            .iter()
            .position(|s| s.is_active)
            .unwrap_or(0);
        let next_idx = (cur_idx + 1) % self.available_servers.len();
        for (i, srv) in self.available_servers.iter_mut().enumerate() {
            srv.is_active = i == next_idx;
        }
        let next_id = self.available_servers.get(next_idx).map(|s| s.id.clone());
        self.selected_server_id = next_id.clone();
        next_id
    }
}
