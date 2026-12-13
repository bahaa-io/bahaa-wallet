#![allow(clippy::unwrap_used)]

use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use bahaa_app_core::{
    Action, App, AppConfig, ChainFamily, Channel, Currency, Direction, EngineConfig, Family, Field,
    Go, KdfParams, Kind, Level, LinkChoice, Marking, Page, PageId, Pick, Registry, Request,
    Showing, Tab, Toggle, Tone, Value, View, Words,
};
use bahaa_testkit::Reply;
use serde_json::{Value as Json, json};
use tokio::sync::{mpsc, watch};

const PASSWORD: &str = "correct horse battery";
const HARDHAT: &str = "test test test test test test test test test test test junk";
const HARDHAT_0: &str = "0xf39Fd6e51aad88F6F4ce6aB8827279cffFb92266";
const FRIEND: &str = "0x3C44CdDdB6a900fa2b585dd299e03d12FA4293BC";
const BOTH: &str = "floor doctor sight adult spare hope fitness limit together ski damp photo car season parade sure fade long diesel toward resource try mobile junk";

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let mut random = [0u8; 8];
        getrandom::fill(&mut random).unwrap();
        Self(std::env::temp_dir().join(format!(
            "bahaa-app-core-{:016x}",
            u64::from_le_bytes(random)
        )))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn offline(keep: impl Fn(ChainFamily) -> bool) -> Registry {
    let mut networks: Vec<_> = Registry::builtin()
        .unwrap()
        .networks()
        .filter(|network| keep(network.family()))
        .cloned()
        .collect();
    for network in &mut networks {
        for endpoint in &mut network.endpoints {
            endpoint.url = "http://127.0.0.1:9/".parse().unwrap();
        }
    }
    Registry::with_networks(networks).unwrap()
}

async fn bsc_node() -> String {
    let url = bahaa_testkit::serve(|request| {
        let result = match request.json()["method"].as_str() {
            Some("eth_chainId") => json!("0x38"),
            Some("eth_getBalance") => json!("0x14d1120d7b160000"),
            Some("eth_call") => json!(format!("0x{:064x}", 0)),
            _ => Json::Null,
        };
        Reply::json(200, &json!({"jsonrpc": "2.0", "id": 1, "result": result}))
    })
    .await;
    url.to_string()
}

fn start(scratch: &Scratch) -> (App, mpsc::Receiver<Request>, watch::Receiver<Arc<View>>) {
    start_with(scratch, offline(|_| true), false)
}

fn engine_config(scratch: &Scratch, registry: Registry) -> EngineConfig {
    EngineConfig {
        kdf: KdfParams {
            memory_kib: 64,
            iterations: 1,
            lanes: 1,
        },
        market: None,
        registry: Some(registry),
        gateways: None,
        swaps: None,
        connect: None,
        ..EngineConfig::new(scratch.0.join("data"))
    }
}

fn start_with(
    scratch: &Scratch,
    registry: Registry,
    updates: bool,
) -> (App, mpsc::Receiver<Request>, watch::Receiver<Arc<View>>) {
    start_config(engine_config(scratch, registry), updates)
}

fn start_config(
    engine: EngineConfig,
    updates: bool,
) -> (App, mpsc::Receiver<Request>, watch::Receiver<Arc<View>>) {
    let (app, requests) = App::start(AppConfig { engine, updates }).unwrap();
    let view = app.view();
    (app, requests, view)
}

async fn until(view: &mut watch::Receiver<Arc<View>>, done: impl Fn(&View) -> bool) -> Arc<View> {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            {
                let current = view.borrow_and_update();
                if done(&current) {
                    return Arc::clone(&current);
                }
            }
            view.changed().await.unwrap();
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out at {:#?}", view.borrow().page))
}

async fn at(view: &mut watch::Receiver<Arc<View>>, page: PageId) -> Arc<View> {
    until(view, |current| current.page.id == page).await
}

fn word_slots(page: &Page) -> Vec<usize> {
    page.inputs()
        .map(|input| input.label.trim_start_matches("Word #").parse().unwrap())
        .collect()
}

fn typed(view: &View, field: Field) -> String {
    view.page
        .inputs()
        .find(|input| input.field == field)
        .map_or_default(|input| input.value.text().to_owned())
}

fn set_password(app: &App) {
    app.act(Action::Type(Field::NewPassword, PASSWORD.to_owned()));
    app.act(Action::Type(Field::Confirm, PASSWORD.to_owned()));
    app.act(Action::Submit);
}

#[tokio::test]
async fn a_new_wallet_is_created_backed_up_and_locked_again() {
    let scratch = Scratch::new();
    let (app, _requests, mut view) = start(&scratch);
    at(&mut view, PageId::Welcome).await;
    app.act(Action::Pick(Pick::Create(Words::Twelve)));
    at(&mut view, PageId::NewPassword).await;
    app.act(Action::Type(Field::NewPassword, "short".to_owned()));
    app.act(Action::Submit);
    until(&mut view, |current| current.page.error.is_some()).await;
    set_password(&app);
    let shown = at(&mut view, PageId::Phrase).await;
    let words: Vec<String> = shown
        .page
        .secret
        .as_ref()
        .unwrap()
        .words()
        .map(str::to_owned)
        .collect();
    assert_eq!(words.len(), 12);
    app.act(Action::Back);
    until(&mut view, |current| !current.toasts.is_empty()).await;
    assert_eq!(view.borrow().page.id, PageId::Phrase);
    app.act(Action::Submit);
    let check = at(&mut view, PageId::Verify).await;
    let slots = word_slots(&check.page);
    assert_eq!(slots.len(), 3);
    for (slot, _) in slots.iter().enumerate() {
        app.act(Action::Type(Field::Word(slot), "wrong".to_owned()));
    }
    app.act(Action::Submit);
    until(&mut view, |current| {
        current
            .page
            .error
            .as_deref()
            .is_some_and(|error| error.contains("doesn't match"))
    })
    .await;
    for (slot, position) in slots.iter().enumerate() {
        app.act(Action::Type(
            Field::Word(slot),
            words[position - 1].to_uppercase(),
        ));
    }
    app.act(Action::Submit);
    let home = at(&mut view, PageId::Portfolio).await;
    assert_eq!(home.tabs.len(), 7);
    assert_eq!(home.tabs[3].label, "Swap");
    assert!(home.tabs[0].selected);
    app.act(Action::Lock);
    at(&mut view, PageId::Unlock).await;
    assert_eq!(view.borrow().tabs.len(), 0);
    app.act(Action::Type(Field::Password, "not it".to_owned()));
    app.act(Action::Submit);
    let wrong = until(&mut view, |current| {
        current.page.error.as_deref() == Some("Wrong password")
    })
    .await;
    assert!(
        matches!(&wrong.page.inputs().next().unwrap().value, Value::Hidden(secret) if secret.expose().is_empty())
    );
    let typed = app.act(Action::Type(Field::Password, PASSWORD.to_owned()));
    let echoed = until(&mut view, |current| current.handled >= typed).await;
    assert!(
        matches!(&echoed.page.inputs().next().unwrap().value, Value::Hidden(secret) if secret.expose() == PASSWORD)
    );
    assert!(!format!("{:?}", echoed.page).contains(PASSWORD));
    app.act(Action::Submit);
    at(&mut view, PageId::Portfolio).await;
    app.shutdown().await.unwrap();
}

async fn imported(scratch: &Scratch) -> (App, mpsc::Receiver<Request>, watch::Receiver<Arc<View>>) {
    imported_on(scratch, offline(|_| true), false).await
}

async fn imported_on(
    scratch: &Scratch,
    registry: Registry,
    updates: bool,
) -> (App, mpsc::Receiver<Request>, watch::Receiver<Arc<View>>) {
    imported_with(engine_config(scratch, registry), updates).await
}

async fn imported_with(
    engine: EngineConfig,
    updates: bool,
) -> (App, mpsc::Receiver<Request>, watch::Receiver<Arc<View>>) {
    let (app, requests, mut view) = start_config(engine, updates);
    at(&mut view, PageId::Welcome).await;
    app.act(Action::Pick(Pick::Import));
    at(&mut view, PageId::Import).await;
    app.act(Action::Type(Field::Phrase, "test test".to_owned()));
    until(&mut view, |current| {
        current
            .page
            .notes
            .first()
            .is_some_and(|note| note.text.contains("12, 15, 18, 21 or 24"))
    })
    .await;
    app.act(Action::Type(Field::Phrase, HARDHAT.to_owned()));
    until(&mut view, |current| {
        current
            .page
            .notes
            .first()
            .is_some_and(|note| note.text.contains("12 words"))
    })
    .await;
    app.act(Action::Submit);
    at(&mut view, PageId::NewPassword).await;
    set_password(&app);
    let home = at(&mut view, PageId::Portfolio).await;
    assert!(
        home.toasts
            .iter()
            .any(|toast| toast.text == "Wallet imported")
    );
    (app, requests, view)
}

#[tokio::test]
async fn an_imported_wallet_can_be_renamed() {
    let scratch = Scratch::new();
    let (app, _requests, mut view) = imported(&scratch).await;
    app.act(Action::Go(Go::Tab(Tab::Settings)));
    until(&mut view, |current| {
        current.page.id == PageId::Settings
            && current
                .page
                .table
                .as_ref()
                .is_some_and(|table| table.rows.len() == 1)
    })
    .await;
    app.act(Action::Go(Go::Wallet(0)));
    at(&mut view, PageId::Wallet).await;
    app.act(Action::Type(Field::Name, "Main".to_owned()));
    app.act(Action::Submit);
    until(&mut view, |current| current.page.title == "Main").await;
    app.shutdown().await.unwrap();
}

#[tokio::test]
async fn receiving_shows_the_address_and_a_payment_link() {
    let scratch = Scratch::new();
    let (app, mut requests, mut view) = imported(&scratch).await;
    app.act(Action::Go(Go::Tab(Tab::Receive)));
    let list = at(&mut view, PageId::ReceiveTo).await;
    let rows = &list.page.table.as_ref().unwrap().rows;
    let evm = rows
        .iter()
        .position(|row| row.cells[0].text == "BNB Smart Chain")
        .unwrap();
    assert_eq!(rows[evm].cells[1].text, "0xf39F…b92266");
    app.act(rows[evm].open.clone().unwrap());
    let shown = at(&mut view, PageId::Receive).await;
    assert_eq!(
        shown.page.headline.as_deref(),
        Some("0xf39F d6e5 1aad 88F6 F4ce 6aB8 8272 79cf fFb9 2266")
    );
    assert_eq!(shown.page.qr.as_deref(), Some(HARDHAT_0));
    app.act(Action::Type(Field::Amount, "1.5".to_owned()));
    until(&mut view, |current| {
        current
            .page
            .qr
            .as_deref()
            .is_some_and(|qr| qr == format!("ethereum:{HARDHAT_0}@56?value=1500000000000000000"))
    })
    .await;
    app.act(Action::Copy);
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(5), requests.recv())
            .await
            .unwrap(),
        Some(Request::Copy(HARDHAT_0.to_owned()))
    );
    app.act(Action::Back);
    at(&mut view, PageId::ReceiveTo).await;
    app.shutdown().await.unwrap();
}

#[tokio::test]
async fn contacts_and_settings_are_saved() {
    let scratch = Scratch::new();
    let (app, _requests, mut view) = imported(&scratch).await;
    app.act(Action::Go(Go::Tab(Tab::Contacts)));
    at(&mut view, PageId::Contacts).await;
    app.act(Action::Go(Go::NewContact));
    let form = at(&mut view, PageId::Contact).await;
    let bsc = form
        .page
        .groups()
        .next()
        .unwrap()
        .choices
        .iter()
        .position(|choice| choice.label == "BNB Smart Chain")
        .unwrap();
    app.act(Action::Pick(Pick::Network(bsc)));
    app.act(Action::Type(Field::Name, "Friend".to_owned()));
    app.act(Action::Type(Field::Address, FRIEND.to_owned()));
    app.act(Action::Submit);
    until(&mut view, |current| {
        current.page.id == PageId::Contacts
            && current.page.table.as_ref().is_some_and(|table| {
                table
                    .rows
                    .first()
                    .is_some_and(|row| row.cells[0].text == "Friend")
            })
    })
    .await;
    app.act(Action::Go(Go::Tab(Tab::Settings)));
    at(&mut view, PageId::Settings).await;
    app.act(Action::Pick(Pick::Currency(Currency::Eur)));
    until(&mut view, |current| {
        current
            .page
            .groups()
            .next()
            .unwrap()
            .choices
            .iter()
            .any(|choice| choice.label == "EUR" && choice.selected)
    })
    .await;
    app.act(Action::Go(Go::Tab(Tab::Send)));
    let empty = at(&mut view, PageId::SendFrom).await;
    assert_eq!(empty.page.form.len(), 0);
    assert_eq!(
        empty.page.buttons[0].action,
        Action::Go(Go::Tab(Tab::Receive))
    );
    app.shutdown().await.unwrap();
}

#[tokio::test]
async fn the_banner_opens_the_network_status() {
    let scratch = Scratch::new();
    let (app, _requests, mut view) = imported(&scratch).await;
    let down = until(&mut view, |current| {
        current
            .banner
            .as_ref()
            .is_some_and(|banner| banner.level == Level::Warning)
    })
    .await;
    let banner = down.banner.clone().unwrap();
    assert!(banner.text.starts_with("Can't reach"));
    app.act(banner.action.clone());
    app.act(banner.action);
    let status = until(&mut view, |current| {
        current.page.id == PageId::Networks
            && current
                .page
                .notes
                .iter()
                .any(|note| note.text.starts_with("BNB Smart Chain: "))
    })
    .await;
    let table = status.page.table.as_ref().unwrap();
    let bsc = table
        .rows
        .iter()
        .find(|row| row.cells[0].text == "BNB Smart Chain")
        .unwrap();
    assert!(matches!(bsc.cells[0].tone, Tone::Brand(_)));
    assert_eq!(bsc.cells[1].text, "Can't reach");
    assert!(
        status
            .page
            .notes
            .iter()
            .any(|note| note.text.starts_with("BNB Smart Chain: "))
    );
    app.act(Action::Back);
    at(&mut view, PageId::Portfolio).await;
    app.act(Action::Go(Go::Tab(Tab::Activity)));
    let activity = at(&mut view, PageId::Activity).await;
    let labels: Vec<(&str, bool)> = activity
        .page
        .groups()
        .map(|group| {
            (
                group.label.as_str(),
                group.choices.iter().any(|choice| choice.selected),
            )
        })
        .collect();
    assert_eq!(labels, [("Show", true), ("Spam", true)]);
    app.act(Action::Pick(Pick::Direction(Direction::Sent)));
    until(&mut view, |current| {
        current.page.groups().next().is_some_and(|group| {
            group
                .choices
                .iter()
                .any(|choice| choice.label == "Sent" && choice.selected)
        })
    })
    .await;
    app.shutdown().await.unwrap();
}

fn hint(view: &View, field: Field) -> Option<(Level, String)> {
    view.page
        .inputs()
        .find(|input| input.field == field)?
        .hint
        .as_ref()
        .map(|hint| (hint.level, hint.text.clone()))
}

#[tokio::test]
async fn sending_starts_from_a_list_and_checks_while_typing() {
    let scratch = Scratch::new();
    let node = bsc_node().await;
    let (app, _requests, mut view) = imported_on(&scratch, bsc_registry(&node), false).await;
    app.act(Action::Go(Go::Tab(Tab::Send)));
    let list = until(&mut view, |current| {
        current.page.id == PageId::SendFrom
            && current
                .page
                .table
                .as_ref()
                .is_some_and(|table| !table.rows.is_empty())
    })
    .await;
    let row = list.page.table.as_ref().unwrap().rows[0].clone();
    assert_eq!(
        row.cells
            .iter()
            .map(|cell| cell.text.as_str())
            .collect::<Vec<_>>(),
        ["BNB", "BNB Smart Chain", "1.5 BNB", "—"]
    );
    app.act(row.open.unwrap());
    let compose = at(&mut view, PageId::Compose).await;
    assert_eq!(compose.page.title, "Send BNB");
    app.act(Action::Type(Field::To, "0x12".to_owned()));
    until(&mut view, |current| {
        hint(current, Field::To).is_some_and(|(level, _)| level == Level::Error)
    })
    .await;
    app.act(Action::Type(Field::To, FRIEND.to_owned()));
    until(&mut view, |current| {
        hint(current, Field::To)
            == Some((Level::Success, "A valid BNB Smart Chain address".to_owned()))
    })
    .await;
    app.act(Action::Type(Field::Amount, "2".to_owned()));
    until(&mut view, |current| {
        hint(current, Field::Amount)
            == Some((Level::Error, "More than you have (1.5 BNB)".to_owned()))
    })
    .await;
    app.act(Action::Type(Field::Amount, "1".to_owned()));
    until(&mut view, |current| {
        current.page.id == PageId::Compose && hint(current, Field::Amount).is_none()
    })
    .await;
    app.act(Action::Toggle(Toggle::Max));
    until(&mut view, |current| {
        typed(current, Field::Amount) == "1.5"
            && hint(current, Field::Amount)
                == Some((
                    Level::Info,
                    "Your whole balance, less the network fee".to_owned(),
                ))
    })
    .await;
    app.act(Action::Type(Field::Amount, "1.2".to_owned()));
    until(&mut view, |current| {
        typed(current, Field::Amount) == "1.2" && hint(current, Field::Amount).is_none()
    })
    .await;
    app.act(Action::Back);
    at(&mut view, PageId::SendFrom).await;
    app.shutdown().await.unwrap();
}

#[tokio::test]
async fn lists_narrow_down_as_the_search_is_typed() {
    let scratch = Scratch::new();
    let node = bsc_node().await;
    let (app, _requests, mut view) = imported_on(&scratch, bsc_registry(&node), false).await;
    app.act(Action::Go(Go::Tab(Tab::Send)));
    until(&mut view, |current| {
        current.page.id == PageId::SendFrom
            && current
                .page
                .table
                .as_ref()
                .is_some_and(|table| !table.rows.is_empty())
    })
    .await;
    let rows = |current: &View| {
        current
            .page
            .table
            .as_ref()
            .map_or(0, |table| table.rows.len())
    };
    for words in ["bnb", "smart chain", "wallet 1"] {
        app.act(Action::Type(Field::Search, words.to_owned()));
        until(&mut view, |current| {
            typed(current, Field::Search) == words
                && rows(current) == 1
                && hint(current, Field::Search) == Some((Level::Info, "1 of 1".to_owned()))
        })
        .await;
    }
    app.act(Action::Type(Field::Search, "eth".to_owned()));
    let missed = until(&mut view, |current| rows(current) == 0).await;
    assert_eq!(
        missed.page.table.as_ref().unwrap().empty,
        "Nothing matches \u{201c}eth\u{201d}"
    );
    app.act(Action::Go(Go::Tab(Tab::Receive)));
    let listed = until(&mut view, |current| {
        current.page.id == PageId::ReceiveTo && rows(current) > 1
    })
    .await;
    let all = rows(&listed);
    let everything = format!("{all} of {all}");
    app.act(Action::Type(Field::Search, HARDHAT_0.to_lowercase()));
    until(&mut view, |current| {
        rows(current) == all
            && hint(current, Field::Search) == Some((Level::Info, everything.clone()))
    })
    .await;
    for words in [format!("{HARDHAT_0} arbitrum"), "usdt avalanche".to_owned()] {
        app.act(Action::Type(Field::Search, words));
        until(&mut view, |current| rows(current) == 1).await;
    }
    app.act(Action::Type(Field::Search, "tron".to_owned()));
    until(&mut view, |current| rows(current) == 0).await;
    app.shutdown().await.unwrap();
}

async fn next_request(requests: &mut mpsc::Receiver<Request>) -> Request {
    tokio::time::timeout(Duration::from_secs(5), requests.recv())
        .await
        .unwrap()
        .unwrap()
}

#[tokio::test]
async fn settings_check_for_updates_hide_balances_and_open_developer_options() {
    let scratch = Scratch::new();
    let (app, mut requests, mut view) = imported_on(&scratch, offline(|_| true), true).await;
    assert_eq!(
        next_request(&mut requests).await,
        Request::CheckUpdates {
            beta: false,
            asked: false
        }
    );
    app.act(Action::Go(Go::Tab(Tab::Settings)));
    at(&mut view, PageId::Settings).await;
    app.act(Action::Pick(Pick::Channel(Channel::Beta)));
    assert_eq!(
        next_request(&mut requests).await,
        Request::CheckUpdates {
            beta: true,
            asked: true
        }
    );
    app.act(Action::Toggle(Toggle::HideBalances));
    until(&mut view, |current| {
        current.page.groups().any(|group| {
            group.label == "Privacy" && group.choices.iter().all(|choice| choice.selected)
        })
    })
    .await;
    app.act(Action::Go(Go::Tab(Tab::Portfolio)));
    until(&mut view, |current| {
        current.page.id == PageId::Portfolio && current.page.headline.as_deref() == Some("••••")
    })
    .await;
    app.act(Action::Go(Go::Tab(Tab::Settings)));
    at(&mut view, PageId::Settings).await;
    app.act(Action::Go(Go::Developer));
    at(&mut view, PageId::Developer).await;
    app.act(Action::Toggle(Toggle::Developer));
    until(&mut view, |current| {
        current
            .page
            .groups()
            .next()
            .is_some_and(|group| group.choices[0].selected)
    })
    .await;
    app.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_private_key_is_checked_while_typing_and_becomes_a_one_account_wallet() {
    let scratch = Scratch::new();
    let (app, _requests, mut view) = start(&scratch);
    at(&mut view, PageId::Welcome).await;
    app.act(Action::Pick(Pick::ImportKey));
    at(&mut view, PageId::ImportKey).await;
    app.act(Action::Type(Field::Key, "0x12".to_owned()));
    until(&mut view, |current| {
        hint(current, Field::Key)
            == Some((
                Level::Error,
                "A private key is 64 hex characters".to_owned(),
            ))
    })
    .await;
    app.act(Action::Type(
        Field::Key,
        "ac0974bec39a17e36ba4a6b4d238ff944bacb478cbed5efcae784d7bf4f2ff80".to_owned(),
    ));
    until(&mut view, |current| {
        hint(current, Field::Key) == Some((Level::Success, "A valid private key".to_owned()))
    })
    .await;
    app.act(Action::Submit);
    at(&mut view, PageId::NewPassword).await;
    set_password(&app);
    at(&mut view, PageId::Portfolio).await;
    app.act(Action::Go(Go::Tab(Tab::Settings)));
    let settings = until(&mut view, |current| {
        current.page.id == PageId::Settings
            && current
                .page
                .table
                .as_ref()
                .is_some_and(|table| !table.rows.is_empty())
    })
    .await;
    let row = &settings.page.table.as_ref().unwrap().rows[0];
    assert_eq!(row.cells[1].text, "Private key, EVM networks");
    app.act(row.open.clone().unwrap());
    let wallet = at(&mut view, PageId::Wallet).await;
    assert_eq!(wallet.page.groups().count(), 0);
    assert!(
        wallet
            .page
            .buttons
            .iter()
            .any(|button| button.label == "Show private key")
    );
    assert!(
        !wallet
            .page
            .buttons
            .iter()
            .any(|button| button.label == "Add account")
    );
    app.shutdown().await.unwrap();
}

fn bsc_registry(node: &str) -> Registry {
    let networks: Vec<_> = offline(|family| family == ChainFamily::Evm)
        .networks()
        .cloned()
        .map(|mut network| {
            if network.id.as_str() == "bsc" {
                network.endpoints.truncate(1);
                network.endpoints[0].url = node.parse().unwrap();
            }
            network
        })
        .collect();
    Registry::with_networks(networks).unwrap()
}

fn counted_switch(page: &Page) -> Option<bool> {
    page.groups()
        .find(|group| group.label == "Portfolio")
        .map(|group| group.choices[0].selected)
}

async fn watching(scratch: &Scratch) -> (App, mpsc::Receiver<Request>, watch::Receiver<Arc<View>>) {
    let registry = bsc_registry(&bsc_node().await);
    let (app, requests, mut view) = start_with(scratch, registry, false);
    at(&mut view, PageId::Welcome).await;
    app.act(Action::Pick(Pick::Watch));
    let page = at(&mut view, PageId::Watch).await;
    assert_eq!(counted_switch(&page.page), Some(true));
    app.act(Action::Type(Field::Address, "hello".to_owned()));
    until(&mut view, |current| {
        hint(current, Field::Address)
            == Some((
                Level::Error,
                "This is not an address on EVM networks".to_owned(),
            ))
    })
    .await;
    app.act(Action::Type(Field::Address, FRIEND.to_owned()));
    until(&mut view, |current| {
        hint(current, Field::Address)
            == Some((Level::Success, "An address on EVM networks".to_owned()))
    })
    .await;
    app.act(Action::Submit);
    at(&mut view, PageId::NewPassword).await;
    set_password(&app);
    let home = at(&mut view, PageId::Portfolio).await;
    assert!(
        home.toasts
            .iter()
            .any(|toast| toast.text == "Watching the address")
    );
    (app, requests, view)
}

async fn watch_wallet_page(app: &App, view: &mut watch::Receiver<Arc<View>>) -> Arc<View> {
    app.act(Action::Go(Go::Tab(Tab::Settings)));
    let settings = until(view, |current| {
        current.page.id == PageId::Settings
            && current
                .page
                .table
                .as_ref()
                .is_some_and(|table| !table.rows.is_empty())
    })
    .await;
    let row = &settings.page.table.as_ref().unwrap().rows[0];
    assert_eq!(row.cells[1].text, "Watch only, EVM networks");
    app.act(row.open.clone().unwrap());
    at(view, PageId::Wallet).await
}

#[tokio::test]
async fn a_watched_address_shows_its_balance_but_is_never_offered_for_sending() {
    let scratch = Scratch::new();
    let (app, _requests, mut view) = watching(&scratch).await;
    until(&mut view, |current| {
        current
            .page
            .table
            .as_ref()
            .is_some_and(|table| !table.rows.is_empty())
    })
    .await;
    app.act(Action::Go(Go::Tab(Tab::Send)));
    let send = at(&mut view, PageId::SendFrom).await;
    assert!(
        send.page
            .table
            .as_ref()
            .is_none_or(|table| table.rows.is_empty())
    );
    let wallet = watch_wallet_page(&app, &mut view).await;
    assert_eq!(counted_switch(&wallet.page), Some(true));
    assert!(
        !wallet
            .page
            .buttons
            .iter()
            .any(|button| button.label.starts_with("Show"))
    );
    app.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_watched_wallet_left_out_of_the_total_is_one_pick_away() {
    let scratch = Scratch::new();
    let (app, _requests, mut view) = watching(&scratch).await;
    watch_wallet_page(&app, &mut view).await;
    app.act(Action::Toggle(Toggle::Counted));
    until(&mut view, |current| {
        current.page.id == PageId::Wallet && counted_switch(&current.page) == Some(false)
    })
    .await;
    app.act(Action::Go(Go::Tab(Tab::Portfolio)));
    let left_out = until(&mut view, |current| {
        current.page.id == PageId::Portfolio
            && current
                .page
                .notes
                .iter()
                .any(|note| note.text.starts_with("1 watch-only wallet"))
    })
    .await;
    assert!(
        left_out
            .page
            .table
            .as_ref()
            .is_some_and(|table| table.rows.is_empty())
    );
    assert!(left_out.page.groups().any(|group| group.label == "Wallets"));
    app.act(Action::Pick(Pick::Wallet(Some(0))));
    until(&mut view, |current| {
        current.page.id == PageId::Portfolio
            && current.page.notes.is_empty()
            && current
                .page
                .table
                .as_ref()
                .is_some_and(|table| !table.rows.is_empty())
    })
    .await;
    app.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_ton_private_key_is_checked_as_ton_and_keeps_the_contract_switch() {
    let scratch = Scratch::new();
    let registry = offline(|family| family != ChainFamily::Ton);
    let (app, _requests, mut view) = start_with(&scratch, registry, false);
    at(&mut view, PageId::Welcome).await;
    app.act(Action::Pick(Pick::ImportKey));
    at(&mut view, PageId::ImportKey).await;
    app.act(Action::Type(
        Field::Key,
        "9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60\
         d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a"
            .to_owned(),
    ));
    until(&mut view, |current| {
        hint(current, Field::Key)
            == Some((
                Level::Error,
                "A private key is 64 hex characters".to_owned(),
            ))
    })
    .await;
    app.act(Action::Pick(Pick::Family(Family::Ton)));
    until(&mut view, |current| {
        hint(current, Field::Key) == Some((Level::Success, "A valid private key".to_owned()))
    })
    .await;
    app.act(Action::Submit);
    at(&mut view, PageId::NewPassword).await;
    set_password(&app);
    at(&mut view, PageId::Portfolio).await;
    app.act(Action::Go(Go::Tab(Tab::Settings)));
    let settings = until(&mut view, |current| {
        current.page.id == PageId::Settings
            && current
                .page
                .table
                .as_ref()
                .is_some_and(|table| !table.rows.is_empty())
    })
    .await;
    let row = &settings.page.table.as_ref().unwrap().rows[0];
    assert_eq!(row.cells[1].text, "Private key, TON");
    app.act(row.open.clone().unwrap());
    let wallet = at(&mut view, PageId::Wallet).await;
    let contract = wallet.page.groups().next().unwrap();
    assert_eq!(contract.label, "TON contract");
    assert!(contract.choices[0].selected);
    app.shutdown().await.unwrap();
}

async fn import_as_ton(app: &App, view: &mut watch::Receiver<Arc<View>>) {
    at(view, PageId::Welcome).await;
    app.act(Action::Pick(Pick::Import));
    at(view, PageId::Import).await;
    app.act(Action::Type(Field::Phrase, BOTH.to_owned()));
    let asked = until(view, |current| current.page.groups().next().is_some()).await;
    assert_eq!(asked.page.groups().next().unwrap().choices.len(), 2);
    app.act(Action::Submit);
    until(view, |current| current.page.error.is_some()).await;
    app.act(Action::Pick(Pick::Kind(Kind::Ton)));
    app.act(Action::Submit);
    at(view, PageId::NewPassword).await;
    set_password(app);
}

#[tokio::test]
async fn a_ton_import_waits_for_the_network_to_pick_the_contract() {
    let scratch = Scratch::new();
    let (app, _requests, mut view) = start(&scratch);
    import_as_ton(&app, &mut view).await;
    let failed = until(&mut view, |current| current.page.error.is_some()).await;
    assert_eq!(failed.page.id, PageId::NewPassword);
    assert!(
        failed
            .page
            .error
            .as_deref()
            .is_some_and(|error| error.starts_with("Network problem"))
    );
    app.shutdown().await.unwrap();
}

#[tokio::test]
async fn words_valid_both_ways_ask_which_wallet_made_them() {
    let scratch = Scratch::new();
    let registry = offline(|family| family != ChainFamily::Ton);
    let (app, _requests, mut view) = start_with(&scratch, registry, false);
    import_as_ton(&app, &mut view).await;
    at(&mut view, PageId::Portfolio).await;
    app.act(Action::Go(Go::Tab(Tab::Settings)));
    until(&mut view, |current| {
        current.page.table.as_ref().is_some_and(|table| {
            table
                .rows
                .first()
                .is_some_and(|row| row.cells[1].text == "TON wallet (W5)")
        })
    })
    .await;
    app.shutdown().await.unwrap();
}

const DEPOSIT: &str = "0x88346a0010f9c3914b9e6d507a7200bdcdede3a5";
const REQUEST_ID: &str = "0x1793720631f6df061cade369e4f053582da6700bb930246d73dc27ffad60ddb9";

fn keccak(raw: &str) -> String {
    use sha3::{Digest, Keccak256};
    use std::fmt::Write as _;
    let bytes: Vec<u8> = (2..raw.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&raw[at..at + 2], 16).unwrap())
        .collect();
    Keccak256::digest(bytes)
        .iter()
        .fold("0x".to_owned(), |mut out, byte| {
            let _ = write!(out, "{byte:02x}");
            out
        })
}

async fn spending_node() -> String {
    let sent = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let url = bahaa_testkit::serve(move |request| {
        let call = request.json();
        let first = call["params"][0].as_str().unwrap_or_default().to_owned();
        let mut sent = sent.lock().unwrap();
        let result = match call["method"].as_str() {
            Some("eth_chainId") => json!("0x38"),
            Some("eth_getBalance") => json!("0x14d1120d7b160000"),
            Some("eth_getTransactionCount") => json!("0x0"),
            Some("eth_feeHistory") => {
                json!({"oldestBlock": "0x1", "baseFeePerGas": ["0x3b9aca00", "0x3b9aca00"]})
            }
            Some("eth_maxPriorityFeePerGas") => json!("0x3b9aca00"),
            Some("eth_estimateGas") => json!("0x5208"),
            Some("eth_getCode") => json!("0x"),
            Some("eth_call") => json!(format!("0x{:064x}", 0)),
            Some("eth_sendRawTransaction") => {
                sent.push(keccak(&first));
                json!(keccak(&first))
            }
            Some("eth_getTransactionReceipt") if sent.contains(&first) => json!({
                "status": "0x1",
                "blockNumber": "0x10",
                "gasUsed": "0x5208",
                "effectiveGasPrice": "0x77359400"
            }),
            _ => Json::Null,
        };
        Reply::json(200, &json!({"jsonrpc": "2.0", "id": 1, "result": result}))
    })
    .await;
    url.to_string()
}

async fn relay() -> String {
    let polls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    bahaa_testkit::serve(move |request| {
        if request.path().starts_with("/intents/status/v3") {
            let done = polls.fetch_add(1, std::sync::atomic::Ordering::SeqCst) >= 2;
            let status = if done { "success" } else { "pending" };
            return Reply::json(200, &json!({ "status": status }));
        }
        let amount = request.json()["amount"].as_str().unwrap().to_owned();
        let data = json!({"from": HARDHAT_0, "to": DEPOSIT, "data": "0x", "value": amount, "chainId": 56});
        Reply::json(
            200,
            &json!({
                "steps": [{
                    "id": "deposit",
                    "kind": "transaction",
                    "requestId": REQUEST_ID,
                    "depositAddress": DEPOSIT,
                    "items": [{"data": data}]
                }],
                "details": {
                    "currencyIn": {"amount": amount},
                    "currencyOut": {"amount": "29800000000000000", "minimumAmount": "29500000000000000"},
                    "timeEstimate": 2
                }
            }),
        )
    })
    .await
    .to_string()
}

fn cells(row: &bahaa_app_core::Row) -> Vec<&str> {
    row.cells.iter().map(|cell| cell.text.as_str()).collect()
}

fn opener(view: &View, wanted: &[&str]) -> Action {
    let table = view.page.table.as_ref().unwrap();
    let row = table.rows.iter().find(|row| cells(row) == wanted).unwrap();
    row.open.clone().unwrap()
}

async fn activity_finds_the_swap(app: &App, view: &mut watch::Receiver<Arc<View>>) {
    app.act(Action::Go(Go::Tab(Tab::Activity)));
    let rows = |current: &View| {
        current
            .page
            .table
            .as_ref()
            .map_or(0, |table| table.rows.len())
    };
    until(view, |current| {
        current.page.id == PageId::Activity && rows(current) == 1
    })
    .await;
    for words in [
        "0.1",
        "eth base",
        "0x88346a0010f9c3914b9e6d507a7200bdcdede3a5",
        "88346a",
        "bnb done",
    ] {
        app.act(Action::Type(Field::Search, words.to_owned()));
        until(view, |current| {
            typed(current, Field::Search) == words
                && rows(current) == 1
                && hint(current, Field::Search) == Some((Level::Info, "1 of 1".to_owned()))
        })
        .await;
    }
    for words in ["ton", "88", "0.2"] {
        app.act(Action::Type(Field::Search, words.to_owned()));
        until(view, |current| {
            typed(current, Field::Search) == words && rows(current) == 0
        })
        .await;
    }
}

async fn swap_app(scratch: &Scratch) -> (App, mpsc::Receiver<Request>, watch::Receiver<Arc<View>>) {
    let node = spending_node().await;
    let mut engine = engine_config(scratch, bsc_registry(&node));
    let mut providers = bahaa_engine::swap::Providers::builtin().unwrap();
    providers.relay.url = relay().await.parse().unwrap();
    providers.oneclick.url = "http://127.0.0.1:9/".parse().unwrap();
    providers.kyberswap.url = "http://127.0.0.1:9/".parse().unwrap();
    providers.velora.url = "http://127.0.0.1:9/".parse().unwrap();
    engine.swaps = Some(providers);
    engine.track_every = Duration::from_millis(50);
    imported_with(engine, false).await
}

async fn routes_shown(view: &mut watch::Receiver<Arc<View>>) -> Arc<View> {
    until(view, |current| {
        current.page.id == PageId::Swap && current.page.table.is_some()
    })
    .await
}

async fn swap_compose(app: &App, view: &mut watch::Receiver<Arc<View>>) {
    app.act(Action::Go(Go::Tab(Tab::Swap)));
    let sources = until(view, |current| {
        current.page.id == PageId::SwapFrom
            && current
                .page
                .table
                .as_ref()
                .is_some_and(|table| !table.rows.is_empty())
    })
    .await;
    app.act(opener(
        &sources,
        &["BNB", "BNB Smart Chain", "1.5 BNB", "—"],
    ));
    let targets = at(view, PageId::SwapTo).await;
    let rows = &targets.page.table.as_ref().unwrap().rows;
    assert!(
        rows.iter()
            .all(|row| cells(row) != ["BNB", "BNB Smart Chain"])
    );
    app.act(opener(&targets, &["ETH", "Base"]));
    at(view, PageId::Swap).await;
}

#[tokio::test]
async fn swapping_everything_shows_the_exact_amount_left_after_the_fee() {
    let scratch = Scratch::new();
    let (app, _requests, mut view) = swap_app(&scratch).await;
    swap_compose(&app, &mut view).await;
    app.act(Action::Toggle(Toggle::Max));
    let filled = until(&mut view, |current| typed(current, Field::Amount) == "1.5").await;
    assert_eq!(
        hint(&filled, Field::Amount),
        Some((
            Level::Info,
            "Your whole balance, less the network fee".to_owned()
        ))
    );
    app.act(Action::Submit);
    let routes = routes_shown(&mut view).await;
    assert_eq!(typed(&routes, Field::Amount), "1.499937");
    assert_eq!(
        hint(&routes, Field::Amount),
        Some((Level::Info, "Everything after the network fee".to_owned()))
    );
    app.act(Action::Submit);
    let review = at(&mut view, PageId::SwapReview).await;
    assert!(
        review
            .page
            .lines
            .iter()
            .any(|line| line.label == "You send" && line.value == "1.499937 BNB ≈ — from Wallet 1")
    );
    app.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_swap_lists_every_route_reviews_the_exact_deposit_and_follows_the_provider() {
    let scratch = Scratch::new();
    let (app, _requests, mut view) = swap_app(&scratch).await;
    swap_compose(&app, &mut view).await;
    app.act(Action::Type(Field::Amount, "0.1".to_owned()));
    app.act(Action::Submit);
    let routes = routes_shown(&mut view).await;
    let table = routes.page.table.as_ref().unwrap();
    assert_eq!(
        cells(&table.rows[0]),
        [
            "Relay · best",
            "0.0298 ETH",
            "—",
            "—",
            "~2 s",
            "the provider"
        ]
    );
    assert!(
        routes
            .page
            .notes
            .iter()
            .any(|note| note.text.starts_with("NEAR Intents: "))
    );
    assert_eq!(routes.page.buttons[0].label, "Review the best route");
    app.act(Action::Submit);
    let review = at(&mut view, PageId::SwapReview).await;
    assert_eq!(review.page.title, "Swap 0.1 BNB to ETH on Base");
    let shown: Vec<(&str, &str)> = review
        .page
        .lines
        .iter()
        .map(|line| (line.label.as_str(), line.value.as_str()))
        .collect();
    for expected in [
        (
            "Provider",
            "Relay · it holds your money until it pays out, and refunds you if it fails",
        ),
        ("You send", "0.1 BNB ≈ — from Wallet 1"),
        (
            "You receive",
            "0.0298 ETH ≈ — · at least 0.0295 ETH, to Wallet 1 on Base",
        ),
        ("Rate", "1 BNB = 0.298 ETH"),
        ("Network fee", "0.000042 BNB ≈ —, paid from your balance"),
        (
            "Deposit to",
            "0x8834 6A00 10F9 c391 4b9e 6d50 7A72 00bD cdED E3a5",
        ),
    ] {
        assert!(shown.contains(&expected), "{expected:?} in {shown:?}");
    }
    app.act(Action::Back);
    at(&mut view, PageId::Swap).await;
    app.act(Action::Pick(Pick::Route(0)));
    at(&mut view, PageId::SwapReview).await;
    app.act(Action::Submit);
    at(&mut view, PageId::Confirm).await;
    app.act(Action::Type(Field::Password, PASSWORD.to_owned()));
    app.act(Action::Submit);
    let done = until(&mut view, |current| {
        current.page.id == PageId::Swapping
            && current
                .page
                .lines
                .first()
                .is_some_and(|line| line.value == "Done")
    })
    .await;
    assert_eq!(done.page.headline.as_deref(), Some("0.1 BNB → ETH"));
    assert!(
        done.toasts
            .iter()
            .any(|toast| toast.text == "Swap done: 0.1 BNB to ETH")
    );
    activity_finds_the_swap(&app, &mut view).await;
    app.shutdown().await.unwrap();
}

const BAYC: &str = "0xbc4ca0eda7647a8ab7c2061c2e118a18a936f13d";
const PLAIN_CATS: &str = "0x3333333333333333333333333333333333333333";

fn abi_text(value: &str) -> String {
    let mut body = hex(value.as_bytes());
    while !body.len().is_multiple_of(64) {
        body.push('0');
    }
    format!("0x{:064x}{:064x}{body}", 32, value.len())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut out, byte| {
        let _ = write!(out, "{byte:02x}");
        out
    })
}

fn nft_call(to: &str, data: &str) -> Json {
    let (name, ids): (&str, &[u64]) = match to {
        BAYC => ("BoredApeYachtClub", &[7_090, 7_091]),
        PLAIN_CATS => ("Plain Cats", &[3, 4]),
        _ => return Json::Null,
    };
    let owner = format!("0x{:0>64}", HARDHAT_0[2..].to_ascii_lowercase());
    match data {
        "0x06fdde03" => json!(abi_text(name)),
        d if d == format!("0x01ffc9a780ac58cd{}", "0".repeat(56)) => json!(format!("0x{:064x}", 1)),
        d if ids.iter().any(|id| d == format!("0x6352211e{id:064x}")) => json!(owner),
        d if d.starts_with("0xc87b56dd") => json!(abi_text("https://example.com/1.json")),
        _ => Json::Null,
    }
}

async fn nft_registry(grown: Arc<AtomicBool>) -> Registry {
    let node = bahaa_testkit::serve(|request| {
        let call = request.json();
        let result = match call["method"].as_str() {
            Some("eth_chainId") => json!("0x1"),
            Some("eth_call") => nft_call(
                &call["params"][0]["to"].as_str().unwrap().to_ascii_lowercase(),
                call["params"][0]["data"].as_str().unwrap(),
            ),
            Some("eth_getBalance" | "eth_getTransactionCount") => json!("0x0"),
            Some("eth_blockNumber") => json!("0x100"),
            Some("eth_getLogs") => json!([]),
            _ => Json::Null,
        };
        if result.is_null() {
            return Reply::json(200, &json!({"jsonrpc": "2.0", "id": 1, "error": {"code": 3, "message": "execution reverted"}}));
        }
        Reply::json(200, &json!({"jsonrpc": "2.0", "id": 1, "result": result}))
    })
    .await;
    let listing = bahaa_testkit::serve(move |request| {
        let item = |contract: &str, id: u64| {
            json!({"id": id.to_string(), "token_type": "ERC-721", "value": "1", "token": {"address_hash": contract, "name": "Listed", "reputation": "ok"}})
        };
        if request.path().contains("/nft") {
            {
                let mut items = vec![item(BAYC, 7_090), item(PLAIN_CATS, 3)];
                if grown.load(Ordering::SeqCst) {
                    items.extend([item(BAYC, 7_091), item(PLAIN_CATS, 4)]);
                }
                Reply::json(200, &json!({"items": items, "next_page_params": null}))
            }
        } else {
            Reply::json(404, &json!({"message": "not here"}))
        }
    })
    .await;
    let mut network = Registry::builtin()
        .unwrap()
        .get(&"ethereum".parse().unwrap())
        .unwrap()
        .clone();
    network.tokens.clear();
    network
        .endpoints
        .retain(|endpoint| !endpoint.url.as_str().contains("routescan"));
    for endpoint in &mut network.endpoints {
        endpoint.url = if endpoint.url.as_str().contains("blockscout") {
            listing.clone()
        } else {
            node.clone()
        };
        endpoint.min_gap_ms = 0;
        endpoint.history_gap_ms = 0;
    }
    Registry::with_networks(vec![network]).unwrap()
}

fn rows(view: &View) -> Vec<Vec<String>> {
    view.page.table.as_ref().map_or_else(Vec::new, |table| {
        table
            .rows
            .iter()
            .map(|row| row.cells.iter().map(|cell| cell.text.clone()).collect())
            .collect()
    })
}

fn line_of(view: &View, label: &str) -> Option<String> {
    view.page
        .lines
        .iter()
        .find(|line| line.label == label)
        .map(|line| line.value.clone())
}

fn buttons(view: &View) -> Vec<String> {
    view.page
        .buttons
        .iter()
        .map(|button| button.label.clone())
        .collect()
}

#[tokio::test]
async fn nfts_from_known_collections_show_and_the_rest_wait_in_hidden() {
    let scratch = Scratch::new();
    let (app, mut requests, mut view) =
        imported_on(&scratch, nft_registry(Arc::default()).await, false).await;
    app.act(Action::Pick(Pick::Showing(Showing::Nfts)));
    let shown = until(&mut view, |current| {
        current.page.id == PageId::Nfts && rows(current).len() == 1
    })
    .await;
    assert_eq!(
        rows(&shown),
        [[
            "Bored Ape Yacht Club #7090",
            "Bored Ape Yacht Club",
            "Ethereum",
            ""
        ]]
    );
    assert_eq!(shown.page.headline.as_deref(), Some("1 NFT"));
    let hidden_choice = shown
        .page
        .groups()
        .find(|group| group.label == "Show")
        .map(|group| group.choices[0].label.clone());
    assert_eq!(hidden_choice.as_deref(), Some("Hidden NFTs (1)"));
    app.act(Action::Toggle(Toggle::HiddenNfts));
    let hidden = until(&mut view, |current| {
        rows(current)
            .first()
            .is_some_and(|row| row[1] == "Plain Cats")
    })
    .await;
    assert_eq!(rows(&hidden)[0][3], "Unknown collection");
    assert!(
        hidden
            .page
            .notes
            .iter()
            .any(|note| note.text.contains("many are spam"))
    );
    app.act(Action::Go(Go::Nft(0)));
    let item = at(&mut view, PageId::Nft).await;
    assert_eq!(
        line_of(&item, "In your list").as_deref(),
        Some("Hidden, not from a known collection")
    );
    assert_eq!(line_of(&item, "Type").as_deref(), Some("ERC-721 NFT"));
    assert_eq!(line_of(&item, "Token").as_deref(), Some("3"));
    assert_eq!(
        buttons(&item),
        ["Send", "Show it", "Copy NFT id", "Open in explorer"]
    );
    app.act(Action::Copy);
    assert_eq!(
        next_request(&mut requests).await,
        Request::Copy("0x3333333333333333333333333333333333333333".to_owned())
    );
    app.act(Action::Pick(Pick::Mark(Marking::Show)));
    let marked = until(&mut view, |current| {
        line_of(current, "In your list").as_deref() == Some("Shown, you chose to show it")
    })
    .await;
    assert!(
        marked
            .toasts
            .iter()
            .any(|toast| toast.text == "Shown in your NFTs")
    );
    assert_eq!(
        buttons(&marked),
        [
            "Send",
            "Hide it",
            "Use the default",
            "Copy NFT id",
            "Open in explorer"
        ]
    );
    app.act(Action::Back);
    let emptied = until(&mut view, |current| {
        current.page.id == PageId::Nfts && rows(current).is_empty()
    })
    .await;
    assert_eq!(
        emptied.page.table.as_ref().unwrap().empty,
        "Nothing is hidden."
    );
    app.act(Action::Toggle(Toggle::HiddenNfts));
    until(&mut view, |current| rows(current).len() == 2).await;
    app.act(Action::Go(Go::Nft(1)));
    at(&mut view, PageId::Nft).await;
    app.act(Action::Go(Go::SendAsset));
    let compose = at(&mut view, PageId::Compose).await;
    assert_eq!(compose.page.title, "Send Plain Cats #3");
    let fields: Vec<Field> = compose.page.inputs().map(|input| input.field).collect();
    assert_eq!(fields, [Field::To]);
    app.act(Action::Go(Go::Tab(Tab::Portfolio)));
    let coins = at(&mut view, PageId::Portfolio).await;
    assert!(coins.page.groups().any(|group| group.label == "View"));

    app.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_new_nft_is_announced_and_listed_in_activity_and_spam_stays_hidden() {
    let scratch = Scratch::new();
    let grown = Arc::new(AtomicBool::new(false));
    let (app, _requests, mut view) =
        imported_on(&scratch, nft_registry(Arc::clone(&grown)).await, false).await;
    app.act(Action::Pick(Pick::Showing(Showing::Nfts)));
    until(&mut view, |current| {
        current.page.id == PageId::Nfts && rows(current).len() == 1
    })
    .await;
    grown.store(true, Ordering::SeqCst);
    app.act(Action::Refresh);
    let noticed = until(&mut view, |current| {
        current
            .toasts
            .iter()
            .any(|toast| toast.text == "New NFT: Bored Ape Yacht Club #7091")
    })
    .await;
    assert!(
        !noticed
            .toasts
            .iter()
            .any(|toast| toast.text.contains("Plain Cats"))
    );
    app.act(Action::Go(Go::Tab(Tab::Activity)));
    let activity = until(&mut view, |current| {
        current.page.id == PageId::Activity
            && rows(current)
                .iter()
                .any(|row| row[1] == "+1 Bored Ape Yacht Club #7091")
    })
    .await;
    assert!(
        !rows(&activity)
            .iter()
            .any(|row| row[1].contains("Plain Cats"))
    );
    assert!(
        activity
            .page
            .notes
            .iter()
            .any(|note| note.text == "1 flagged transfer is hidden")
    );
    let position = rows(&activity)
        .iter()
        .position(|row| row[1] == "+1 Bored Ape Yacht Club #7091")
        .unwrap();
    app.act(
        activity.page.table.as_ref().unwrap().rows[position]
            .open
            .clone()
            .unwrap(),
    );
    let found = at(&mut view, PageId::Transfer).await;
    assert_eq!(found.page.title, "NFT received");
    assert_eq!(
        found.page.headline.as_deref(),
        Some("Bored Ape Yacht Club #7091")
    );
    assert_eq!(
        line_of(&found, "Collection").as_deref(),
        Some("Bored Ape Yacht Club")
    );
    assert_eq!(buttons(&found)[0], "Open the NFT");
    app.act(Action::Go(Go::Nft(0)));
    let opened = at(&mut view, PageId::Nft).await;
    assert_eq!(opened.page.title, "Bored Ape Yacht Club #7091");
    app.act(Action::Back);
    at(&mut view, PageId::Transfer).await;
    app.act(Action::Back);
    at(&mut view, PageId::Activity).await;
    app.act(Action::Toggle(Toggle::HideSpam));
    let everything = until(&mut view, |current| {
        rows(current).iter().any(|row| row[1] == "+1 Plain Cats #4")
    })
    .await;
    let hidden = rows(&everything)
        .into_iter()
        .find(|row| row[1] == "+1 Plain Cats #4")
        .unwrap();
    assert_eq!(hidden[4], "Hidden NFT");
    app.shutdown().await.unwrap();
}

async fn ens_node(stored: Arc<std::sync::Mutex<String>>) -> String {
    let word = |value: usize| format!("{value:064x}");
    let url = bahaa_testkit::serve(move |request| {
        let result = match request.json()["method"].as_str() {
            Some("eth_chainId") => json!("0x1"),
            Some("eth_call")
                if request.json()["params"][0]["data"]
                    .as_str()
                    .is_some_and(|data| data.starts_with("0x5d78a217")) =>
            {
                let name = "friend.eth";
                json!(format!(
                    "0x{}{}{}{}{}",
                    word(96),
                    word(0x4976),
                    word(0x4977),
                    word(name.len()),
                    format!("{:0<64}", bahaa_engine::hex::encode(name.as_bytes()))
                ))
            }
            Some("eth_call") => {
                let address = stored
                    .lock()
                    .unwrap()
                    .trim_start_matches("0x")
                    .to_lowercase();
                let inner = format!("{}{}{address}{}", word(32), word(20), "0".repeat(24));
                json!(format!(
                    "0x{}{}{}{inner}",
                    word(64),
                    word(0x4976),
                    word(inner.len() / 2)
                ))
            }
            _ => Json::Null,
        };
        Reply::json(200, &json!({"jsonrpc": "2.0", "id": 1, "result": result}))
    })
    .await;
    url.to_string()
}

async fn sending_with_ens(
    scratch: &Scratch,
    stored: &Arc<std::sync::Mutex<String>>,
) -> (App, mpsc::Receiver<Request>, watch::Receiver<Arc<View>>) {
    let ens = ens_node(Arc::clone(stored)).await;
    let networks: Vec<_> = bsc_registry(&spending_node().await)
        .networks()
        .cloned()
        .map(|mut network| {
            if network.id.as_str() == "ethereum" {
                network.endpoints.truncate(1);
                network.endpoints[0].url = ens.parse().unwrap();
            }
            network
        })
        .collect();
    let registry = Registry::with_networks(networks).unwrap();
    let (app, requests, mut view) = imported_on(scratch, registry, false).await;
    app.act(Action::Go(Go::Tab(Tab::Send)));
    let list = until(&mut view, |current| {
        current.page.id == PageId::SendFrom
            && current.page.table.as_ref().is_some_and(|table| {
                table
                    .rows
                    .iter()
                    .any(|row| cells(row)[1] == "BNB Smart Chain")
            })
    })
    .await;
    let row = list
        .page
        .table
        .as_ref()
        .unwrap()
        .rows
        .iter()
        .find(|row| cells(row)[1] == "BNB Smart Chain")
        .unwrap()
        .clone();
    app.act(row.open.unwrap());
    let compose = at(&mut view, PageId::Compose).await;
    assert_eq!(
        hint(&compose, Field::To),
        Some((
            Level::Info,
            "An address, or a name like name.eth".to_owned()
        ))
    );
    (app, requests, view)
}

#[tokio::test]
async fn an_address_with_a_name_shows_it_on_the_review_and_a_second_enter_sends_once() {
    let scratch = Scratch::new();
    let stored = Arc::new(std::sync::Mutex::new(FRIEND.to_owned()));
    let (app, _requests, mut view) = sending_with_ens(&scratch, &stored).await;
    app.act(Action::Type(Field::To, FRIEND.to_owned()));
    until(&mut view, |current| {
        hint(current, Field::To)
            == Some((
                Level::Success,
                "friend.eth points to this address".to_owned(),
            ))
    })
    .await;
    app.act(Action::Type(Field::Amount, "1".to_owned()));
    app.act(Action::Submit);
    let review = at(&mut view, PageId::Review).await;
    assert!(
        review
            .page
            .lines
            .iter()
            .any(|line| line.label == "Name" && line.value == "friend.eth via ENS"),
        "{:?}",
        review.page.lines
    );
    app.act(Action::Submit);
    at(&mut view, PageId::Confirm).await;
    app.act(Action::Type(Field::Password, PASSWORD.to_owned()));
    app.act(Action::Submit);
    app.act(Action::Submit);
    let sent = at(&mut view, PageId::Sent).await;
    assert_eq!(sent.page.error, None);
    app.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_pasted_payment_link_says_it_filled_in_the_form() {
    let scratch = Scratch::new();
    let stored = Arc::new(std::sync::Mutex::new(FRIEND.to_owned()));
    let (app, _requests, mut view) = sending_with_ens(&scratch, &stored).await;
    let linked = |current: &View| {
        current
            .page
            .notes
            .iter()
            .any(|note| note.text.starts_with("Filled in from a payment link"))
    };
    app.act(Action::Type(
        Field::To,
        format!("ethereum:{FRIEND}@56?value=1500000000000000000"),
    ));
    let filled = until(&mut view, |current| linked(current)).await;
    assert!(
        filled
            .page
            .form
            .iter()
            .any(|item| format!("{item:?}").contains("1.5")),
        "{:?}",
        filled.page.form
    );
    app.act(Action::Type(Field::To, FRIEND.to_owned()));
    until(&mut view, |current| !linked(current)).await;
    app.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_name_is_looked_up_shown_on_the_review_and_checked_again_before_sending() {
    let scratch = Scratch::new();
    let stored = Arc::new(std::sync::Mutex::new(FRIEND.to_owned()));
    let (app, _requests, mut view) = sending_with_ens(&scratch, &stored).await;
    app.act(Action::Type(Field::To, "Friend.ETH".to_owned()));
    until(&mut view, |current| {
        hint(current, Field::To).is_some_and(|(level, text)| {
            level == Level::Success && text.starts_with("ENS name for 0x3C44")
        })
    })
    .await;
    app.act(Action::Type(Field::Amount, "1".to_owned()));
    app.act(Action::Submit);
    let review = at(&mut view, PageId::Review).await;
    assert!(
        review
            .page
            .lines
            .iter()
            .any(|line| line.label == "Name" && line.value == "friend.eth via ENS"),
        "{:?}",
        review.page.lines
    );
    *stored.lock().unwrap() = HARDHAT_0.to_owned();
    app.act(Action::Submit);
    at(&mut view, PageId::Confirm).await;
    app.act(Action::Type(Field::Password, PASSWORD.to_owned()));
    app.act(Action::Submit);
    until(&mut view, |current| {
        current.page.error.as_deref()
            == Some(
                "This name now points to another address. Go back and review the transfer again.",
            )
    })
    .await;
    *stored.lock().unwrap() = FRIEND.to_owned();
    app.act(Action::Type(Field::Password, PASSWORD.to_owned()));
    app.act(Action::Submit);
    at(&mut view, PageId::Sent).await;
    app.shutdown().await.unwrap();
}

fn toasted(view: &View, text: &str) -> bool {
    view.toasts.iter().any(|toast| toast.text == text)
}

async fn connect_demo(
    app: &App,
    view: &mut watch::Receiver<Arc<View>>,
    dapp: &mut bahaa_testkit::bridge::Dapp,
) {
    let details = bahaa_testkit::bridge::manifest("Demo App").await;
    app.act(Action::Go(Go::Tab(Tab::Settings)));
    let settings = at(view, PageId::Settings).await;
    assert!(
        settings
            .page
            .buttons
            .iter()
            .any(|button| button.action == Action::Go(Go::ConnectApp))
    );
    app.act(Action::Go(Go::ConnectApp));
    at(view, PageId::ConnectApp).await;
    app.act(Action::Submit);
    until(view, |current| current.page.error.is_some()).await;
    app.act(Action::Type(Field::Link, dapp.link(&details, true)));
    app.act(Action::Submit);
    let invite = at(view, PageId::Invite).await;
    assert_eq!(invite.page.title, "Connect to Demo App");
    assert!(
        invite
            .page
            .lines
            .iter()
            .any(|line| line.value == "Your address and a sign-in signature")
    );
    assert_eq!(invite.page.groups().next().unwrap().choices.len(), 1);
    app.act(Action::Type(Field::Password, PASSWORD.to_owned()));
    app.act(Action::Submit);
    until(view, |current| {
        current.page.id == PageId::Settings && toasted(current, "Connected to Demo App")
    })
    .await;
    assert_eq!(dapp.next().await["event"], "connect");
}

#[tokio::test]
async fn an_app_connects_gets_its_request_answered_and_is_disconnected() {
    use bahaa_engine::connect::Bridges;
    use bahaa_testkit::bridge::{Dapp, Relay, bridge};
    let scratch = Scratch::new();
    let relay = Relay::default();
    let engine = EngineConfig {
        connect: Some(Bridges {
            default: bridge(relay.clone()).await,
            list: None,
        }),
        ..engine_config(&scratch, offline(|_| true))
    };
    let (app, _requests, mut view) = imported_with(engine, false).await;
    let mut dapp = Dapp::new(&relay);
    connect_demo(&app, &mut view, &mut dapp).await;
    app.act(Action::Go(Go::Apps));
    let apps = until(&mut view, |current| {
        current.page.id == PageId::Apps
            && current
                .page
                .table
                .as_ref()
                .is_some_and(|table| table.rows.len() == 1)
    })
    .await;
    assert_eq!(
        apps.page.table.as_ref().unwrap().rows[0].cells[0].text,
        "Demo App"
    );

    dapp.send(
        "signData",
        &json!({"type": "text", "text": "Sign in to Demo"}),
        1,
    );
    until(&mut view, |current| {
        current.banner.as_ref().is_some_and(|banner| {
            banner.action == Action::Go(Go::Requests)
                && banner.text == "Demo App is waiting for your approval"
        }) && toasted(current, "Demo App sent a request")
    })
    .await;
    app.act(Action::Go(Go::Requests));
    let request = until(&mut view, |current| {
        current.page.id == PageId::Request
            && current.page.text.as_deref() == Some("Sign in to Demo")
    })
    .await;
    assert_eq!(request.page.title, "Demo App asks you to sign");
    app.act(Action::Submit);
    at(&mut view, PageId::Approve).await;
    app.act(Action::Type(Field::Password, "wrong password".to_owned()));
    app.act(Action::Submit);
    until(&mut view, |current| current.page.error.is_some()).await;
    app.act(Action::Type(Field::Password, PASSWORD.to_owned()));
    app.act(Action::Submit);
    until(&mut view, |current| {
        current.page.id == PageId::Apps && toasted(current, "Signed for Demo App")
    })
    .await;
    let answer = dapp.next().await;
    assert_eq!(answer["id"], "1");
    assert!(answer["result"]["signature"].is_string());

    dapp.send("signData", &json!({"type": "text", "text": "Again"}), 2);
    until(&mut view, |current| {
        current
            .banner
            .as_ref()
            .is_some_and(|banner| banner.action == Action::Go(Go::Requests))
    })
    .await;
    app.act(Action::Go(Go::Requests));
    at(&mut view, PageId::Request).await;
    app.act(Action::Pick(Pick::Decline));
    until(&mut view, |current| current.page.id == PageId::Apps).await;
    assert_eq!(dapp.next().await["error"]["code"], 300);

    app.act(Action::Go(Go::App(0)));
    let page = at(&mut view, PageId::App).await;
    assert_eq!(page.page.title, "Demo App");
    app.act(Action::Pick(Pick::Disconnect));
    until(&mut view, |current| {
        toasted(current, "Disconnected from Demo App")
            && current
                .page
                .table
                .as_ref()
                .is_some_and(|table| table.rows.is_empty())
    })
    .await;
    assert_eq!(dapp.next().await["event"], "disconnect");
}

fn held_name_answer(data: &str) -> String {
    let word = |value: usize| format!("{value:064x}");
    let own = HARDHAT_0[2..].to_lowercase();
    let address = |hex: &str| format!("0x{hex:0>64}");
    match &data[2..10] {
        "44c9af28" => format!("0x{}{}", word(1), "0".repeat(256)),
        "02571be3" => address(&own),
        "0178b8bf" => address(&"23".repeat(20)),
        "9061b923" => {
            let args = &data[10..];
            let at = |offset: usize| {
                usize::from_str_radix(&args[offset * 2..offset * 2 + 64], 16).unwrap()
            };
            let batch = at(32);
            let count = at(batch + 32 + 4 + 32);
            let items: Vec<String> = (0..count)
                .map(|index| {
                    let answer = if index == 0 {
                        format!("{}{}{own}{}", word(32), word(20), "0".repeat(24))
                    } else {
                        format!("{}{}", word(32), word(0))
                    };
                    format!("{}{answer}", word(answer.len() / 2))
                })
                .collect();
            let mut offsets = String::new();
            let mut next = count * 32;
            for item in &items {
                offsets.push_str(&word(next));
                next += item.len() / 2;
            }
            let result = format!("{}{}{offsets}{}", word(32), word(count), items.concat());
            format!(
                "0x{}{}{}{result}",
                word(64),
                word(0x23),
                word(result.len() / 2)
            )
        }
        "5d78a217" => format!("0x{}{}{}{}", word(96), word(0), word(0), word(0)),
        _ => format!("0x{}", word(4_000_000_000)),
    }
}

#[tokio::test]
async fn a_typed_name_shows_who_holds_it_and_offers_the_holders_changes() {
    let scratch = Scratch::new();
    let url = bahaa_testkit::serve(|request| {
        let call = request.json();
        let result = match call["method"].as_str() {
            Some("eth_chainId") => json!("0x1"),
            Some("eth_call") => json!(held_name_answer(
                call["params"][0]["data"].as_str().unwrap()
            )),
            _ => Json::Null,
        };
        Reply::json(200, &json!({"jsonrpc": "2.0", "id": 1, "result": result}))
    })
    .await;
    let networks: Vec<_> = offline(|family| family == ChainFamily::Evm)
        .networks()
        .cloned()
        .map(|mut network| {
            if network.id.as_str() == "ethereum" {
                network.endpoints.truncate(1);
                network.endpoints[0].url = url.clone();
            }
            network
        })
        .collect();
    let (app, _requests, mut view) =
        imported_on(&scratch, Registry::with_networks(networks).unwrap(), false).await;
    app.act(Action::Go(Go::Tab(Tab::Settings)));
    at(&mut view, PageId::Settings).await;
    app.act(Action::Go(Go::Names));
    at(&mut view, PageId::Names).await;
    app.act(Action::Type(Field::Name, "Alice.eth".to_owned()));
    app.act(Action::Submit);
    let page = at(&mut view, PageId::Name).await.page.clone();
    assert_eq!(page.title, "alice.eth");
    let value = |label: &str| {
        page.lines
            .iter()
            .find(|line| line.label == label)
            .map(|line| line.value.clone())
    };
    assert_eq!(value("Network").as_deref(), Some("Ethereum"));
    assert!(value("Held by").unwrap().ends_with("(Wallet 1)"));
    assert!(value("Points to").unwrap().ends_with("(Wallet 1)"));
    assert!(value("Expires").is_some());
    assert!(value("Primary name of").is_none());
    assert_eq!(page.notes.len(), 1);
    let labels: Vec<&str> = page
        .buttons
        .iter()
        .map(|button| button.label.as_str())
        .collect();
    assert_eq!(
        labels,
        [
            "Link to this wallet",
            "Link to another address",
            "Unlink",
            "Set as my primary name"
        ]
    );
    app.act(Action::Pick(Pick::Link(LinkChoice::Elsewhere)));
    at(&mut view, PageId::LinkTo).await;
    app.act(Action::Type(Field::To, FRIEND.to_owned()));
    let typed = until(&mut view, |current| hint(current, Field::To).is_some()).await;
    assert_eq!(
        hint(&typed, Field::To),
        Some((Level::Success, "A valid Ethereum address".to_owned()))
    );
    app.shutdown().await.unwrap();
}
