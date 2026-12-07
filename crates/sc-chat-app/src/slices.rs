use sc_app::{Builder, Event, Family, Slice};
use sc_chat::{ChatSettings, NotifyPrefs};

use crate::backdrop::ChatBackdrop;
use crate::badge::ChatBadge;
use crate::caps::ChatCaps;
use crate::compose::ChatCompose;
use crate::conv::ChatConv;
use crate::devices::ChatDevices;
use crate::drop::{ChatDrop, ChatDropNotice};
use crate::embeds_tab::ChatEmbeds;
use crate::gallery::ChatGallery;
use crate::list::ChatList;
use crate::members::ChatMembers;
use crate::message::ChatMsg;
use crate::notify::{ChatOpened, ChatToast};
use crate::people::{ChatTyping, ChatUser};
use crate::pictures::ChatPicture;
use crate::public::ChatPublic;
use crate::search::ChatSearch;
use crate::status::ChatState;
use crate::storage::ChatStorage;
use crate::thread::ChatThread;
use crate::uploads::ChatUpload;
use crate::{
    BACKDROP_FAMILY, BADGE_KEY, COMPOSE_FAMILY, CONFIG_KEY, CONV_FAMILY, DEVICES_KEY, DROP_EVENT,
    DROP_KEY, EMBEDS_FAMILY, GALLERY_FAMILY, LIST_KEY, MEDIA_FAMILY, MEMBERS_FAMILY, MSG_FAMILY,
    NOTIFY_KEY, OPEN_EVENT, PUBLIC_KEY, SEARCH_KEY, SETTINGS_KEY, STATUS_KEY, STORAGE_KEY,
    THREAD_FAMILY, TOASTS_KEY, TYPING_FAMILY, UPLOAD_FAMILY, USER_FAMILY,
};

pub(crate) struct Slices {
    pub(crate) status: Slice<ChatState>,
    pub(crate) config: Slice<Option<ChatCaps>>,
    pub(crate) badge: Slice<ChatBadge>,
    pub(crate) list: Slice<ChatList>,
    pub(crate) convs: Family<ChatConv>,
    pub(crate) threads: Family<ChatThread>,
    pub(crate) msgs: Family<ChatMsg>,
    pub(crate) compose: Family<ChatCompose>,
    pub(crate) typing: Family<ChatTyping>,
    pub(crate) members: Family<ChatMembers>,
    pub(crate) users: Family<ChatUser>,
    pub(crate) search: Slice<ChatSearch>,
    pub(crate) settings: Slice<Option<ChatSettings>>,
    pub(crate) devices: Slice<ChatDevices>,
    pub(crate) public: Slice<ChatPublic>,
    pub(crate) notify: Slice<NotifyPrefs>,
    pub(crate) toasts: Slice<Vec<ChatToast>>,
    pub(crate) uploads: Family<ChatUpload>,
    pub(crate) pictures: Family<ChatPicture>,
    pub(crate) backdrops: Family<ChatBackdrop>,
    pub(crate) galleries: Family<ChatGallery>,
    pub(crate) embed_tabs: Family<ChatEmbeds>,
    pub(crate) storage: Slice<ChatStorage>,
    pub(crate) drop: Slice<ChatDrop>,
    pub(crate) drop_notice: Event<ChatDropNotice>,
    pub(crate) opened: Event<ChatOpened>,
}

impl Slices {
    pub(crate) fn register(app: &mut Builder) -> Self {
        Self {
            status: app.slice(STATUS_KEY, ChatState::default()),
            config: app.slice(CONFIG_KEY, None),
            badge: app.slice(BADGE_KEY, ChatBadge::default()),
            list: app.slice(LIST_KEY, ChatList::default()),
            convs: app.family(CONV_FAMILY),
            threads: app.family(THREAD_FAMILY),
            msgs: app.family(MSG_FAMILY),
            compose: app.family(COMPOSE_FAMILY),
            typing: app.family(TYPING_FAMILY),
            members: app.family(MEMBERS_FAMILY),
            users: app.family(USER_FAMILY),
            search: app.slice(SEARCH_KEY, ChatSearch::default()),
            settings: app.slice(SETTINGS_KEY, None),
            devices: app.slice(DEVICES_KEY, ChatDevices::default()),
            public: app.slice(PUBLIC_KEY, ChatPublic::default()),
            notify: app.slice(NOTIFY_KEY, NotifyPrefs::default()),
            toasts: app.slice(TOASTS_KEY, Vec::new()),
            uploads: app.family(UPLOAD_FAMILY),
            pictures: app.family(MEDIA_FAMILY),
            backdrops: app.family(BACKDROP_FAMILY),
            galleries: app.family(GALLERY_FAMILY),
            embed_tabs: app.family(EMBEDS_FAMILY),
            storage: app.slice(STORAGE_KEY, ChatStorage::default()),
            drop: app.slice(DROP_KEY, ChatDrop::default()),
            drop_notice: app.event(DROP_EVENT),
            opened: app.event(OPEN_EVENT),
        }
    }
}
