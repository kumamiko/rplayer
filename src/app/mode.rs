use serde::{Deserialize, Serialize};
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Normal,
    Search,
    Help,
    Cover,
    Focus,
    Theme,
    Custom,
    Library,
    Path,
    Confirm,
}
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    #[default]
    Library,
    Queue,
    Lyrics,
    Favorites,
}

impl View {
    pub const TABS: [Self; 4] = [Self::Library, Self::Queue, Self::Lyrics, Self::Favorites];

    pub fn is_catalog(self) -> bool {
        matches!(self, Self::Library | Self::Favorites)
    }

    pub fn cycle(self, backwards: bool) -> Self {
        let i = Self::TABS.iter().position(|&v| v == self).unwrap();
        let n = Self::TABS.len();
        Self::TABS[(i + if backwards { n - 1 } else { 1 }) % n]
    }
}

macro_rules! cycle {
    ($name:ident,$a:ident:$at:literal,$b:ident:$bt:literal,$c:ident:$ct:literal,$d:ident:$dt:literal) => {
        #[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
        pub enum $name {
            #[default]
            $a,
            $b,
            $c,
            $d,
        }
        impl $name {
            pub fn next(self) -> Self {
                match self {
                    Self::$a => Self::$b,
                    Self::$b => Self::$c,
                    Self::$c => Self::$d,
                    Self::$d => Self::$a,
                }
            }
            pub fn as_str(self) -> &'static str {
                match self {
                    Self::$a => $at,
                    Self::$b => $bt,
                    Self::$c => $ct,
                    Self::$d => $dt,
                }
            }
        }
    };
}
cycle!(SearchMode,TitleArtist:"歌曲 / 歌手",Artist:"歌手",Album:"专辑",Filename:"文件名");
cycle!(SortMode,Title:"歌曲",Artist:"歌手",Album:"专辑",Folder:"目录");
cycle!(PlayMode,None:"顺序",Single:"单曲循环",All:"列表循环",Shuffle:"随机");
