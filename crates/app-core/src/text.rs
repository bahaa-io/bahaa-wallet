use bahaa_engine::swap::{
    self, Charged, CostKind, Custody, Method, Provider, Refusal, SwapRecord, SwapStatus,
};
use bahaa_engine::{
    AskKind, Caution, ChainFamily, EngineError, Fake, FeeItem, Lock, NameService, NftKind,
    RateUnit, Replace, SentStatus, Span, Status, TonContract,
};

use crate::action::{Channel, Direction, Tab};
use crate::core::Ctx;
use crate::format;

pub(crate) const NO_VALUE: &str = "—";
pub(crate) const UNKNOWN: &str = "?";
pub(crate) const JUST_NOW: &str = "just now";
pub(crate) const LOADING: &str = "Loading…";
pub(crate) const STARTING: &str = "Opening your wallet…";

pub(crate) const WELCOME: &str = "Welcome to Bahaa Wallet";
pub(crate) const WELCOME_TEXT: &str =
    "Your keys stay on this device. Create a new wallet or import one you already have.";
pub(crate) const ADD_WALLET: &str = "Add a wallet";
pub(crate) const CREATE: &str = "Create";
pub(crate) const IMPORT: &str = "Import";
pub(crate) const WORDS_12: &str = "12 words";
pub(crate) const WORDS_24: &str = "24 words";
pub(crate) const WATCH: &str = "Watch";
pub(crate) const WATCH_TITLE: &str = "Watch an address";
pub(crate) const WATCH_TEXT: &str =
    "Follow the balances and activity of any address. A watch-only wallet can't send.";
pub(crate) const WATCH_ONLY: &str = "Watch only";
pub(crate) const WATCH_ADDED: &str = "Watching the address";
pub(crate) const COUNT_IN_TOTAL: &str = "Count in my total";
pub(crate) const IMPORT_KEY: &str = "Import a private key";
pub(crate) const IMPORT_KEY_TEXT: &str = "Paste a private key exported from another wallet. One key is one account, on EVM networks, Tron, TON, Solana or Bitcoin.";
pub(crate) const PRIVATE_KEY: &str = "Private key";
pub(crate) const USE_FOR: &str = "Use it for";
pub(crate) const EVM_NETWORKS: &str = "EVM networks";
pub(crate) const TRON: &str = "Tron";
pub(crate) const TON: &str = "TON";
pub(crate) const SOLANA: &str = "Solana";
pub(crate) const BITCOIN: &str = "Bitcoin";
pub(crate) const KEY_OK: &str = "A valid private key";
pub(crate) const SET_PASSWORD: &str = "Set a password";
pub(crate) const SET_PASSWORD_TEXT: &str =
    "This password unlocks the wallet on this device. It can't be recovered, so keep it safe.";
pub(crate) const NEW_PASSWORD: &str = "New password";
pub(crate) const CONFIRM_PASSWORD: &str = "Type it again";
pub(crate) const CURRENT_PASSWORD: &str = "Current password";
pub(crate) const PASSWORD: &str = "Password";
pub(crate) const PASSWORD_SHORT: &str = "Use at least 8 characters";
pub(crate) const PASSWORD_MISMATCH: &str = "The two passwords don't match";
pub(crate) const PASSWORD_WEAK: &str = "Short passwords are easier to guess, 12 or more is better";
pub(crate) const PASSWORD_CHANGED: &str = "Password changed";
pub(crate) const ENTER_PASSWORD: &str = "Enter your password";
pub(crate) const YOUR_PHRASE: &str = "Your recovery phrase";
pub(crate) const YOUR_PHRASE_TEXT: &str = "Write these words down, in order, and keep them offline. Anyone with them can take your funds; without them a lost device means lost funds.";
pub(crate) const WROTE_IT_DOWN: &str = "I wrote it down";
pub(crate) const PHRASE_FIRST: &str = "Back up your recovery phrase first";
pub(crate) const CHECK_PHRASE: &str = "Check your phrase";
pub(crate) const CHECK_PHRASE_TEXT: &str = "Type these words from your recovery phrase.";
pub(crate) const CHECK: &str = "Check";
pub(crate) const BACKED_UP: &str = "Your recovery phrase is backed up";
pub(crate) const IMPORT_TITLE: &str = "Import a wallet";
pub(crate) const IMPORT_TEXT: &str =
    "Type your recovery phrase, words separated by spaces. Add the passphrase only if you set one.";
pub(crate) const PHRASE: &str = "Recovery phrase";
pub(crate) const PASSPHRASE: &str = "Passphrase (optional)";
pub(crate) const LOOKS_TON: &str = "A TON wallet phrase";
pub(crate) const AMBIGUOUS: &str =
    "These words work as a multi-chain phrase and as a TON wallet phrase";
pub(crate) const WHICH_APP: &str = "Which kind of wallet made them?";
pub(crate) const KIND_MULTI_CHAIN: &str = "Multi-chain wallet";
pub(crate) const KIND_TON: &str = "TON wallet";
pub(crate) const CHOOSE_KIND: &str = "Choose which kind of wallet made these words";
pub(crate) const IMPORTED: &str = "Wallet imported";
pub(crate) const CONTINUE: &str = "Continue";
pub(crate) const UNLOCK: &str = "Unlock your wallet";
pub(crate) const UNLOCK_BUTTON: &str = "Unlock";

pub(crate) const PORTFOLIO: &str = "Portfolio";
pub(crate) const PORTFOLIO_COLUMNS: [&str; 5] = ["Asset", "Network", "Price", "Amount", "Value"];
pub(crate) const HOLDING_COLUMNS: [&str; 5] = ["Wallet", "Account", "Address", "Amount", "Value"];
pub(crate) const WALLETS: &str = "Wallets";
pub(crate) const ALL_WALLETS: &str = "All";
pub(crate) const SHOW: &str = "Show";
pub(crate) const EMPTY_BALANCES: &str = "Empty balances";
pub(crate) const NO_ASSETS: &str = "Nothing here yet. Receive coins to see them.";
pub(crate) const VIEW: &str = "View";
pub(crate) const COINS: &str = "Coins";
pub(crate) const NFTS: &str = "NFTs";
pub(crate) const NFT: &str = "NFT";
pub(crate) const UNNAMED_NFT: &str = "Unnamed NFT";
pub(crate) const HIDDEN_NFTS: &str = "Hidden NFTs";
pub(crate) const NFT_COLUMNS: [&str; 4] = ["Name", "Collection", "Network", "Note"];
pub(crate) const NO_NFTS: &str = "No NFTs to show. NFTs from known collections appear here.";
pub(crate) const NO_HIDDEN_NFTS: &str = "Nothing is hidden.";
pub(crate) const HIDDEN_NFTS_NOTE: &str = "These NFTs aren't from a collection this wallet knows, and many are spam. Open one to show it.";
pub(crate) const COLLECTION: &str = "Collection";
pub(crate) const HELD: &str = "You hold";
pub(crate) const LISTED: &str = "In your list";
pub(crate) const SEND_LOCK: &str = "Sending";
pub(crate) const TOKEN_NUMBER: &str = "Token";
pub(crate) const SHOW_IT: &str = "Show it";
pub(crate) const HIDE_IT: &str = "Hide it";
pub(crate) const USE_DEFAULT: &str = "Use the default";
pub(crate) const SHOWN_NOW: &str = "Shown in your NFTs";
pub(crate) const HIDDEN_NOW: &str = "Moved to Hidden NFTs";
pub(crate) const DEFAULT_NOW: &str = "Back to the default choice";
pub(crate) const BY_YOU: &str = "Hidden by you";
pub(crate) const LOOKS_FAKE: &str = "Looks fake";
pub(crate) const FLAGGED: &str = "Flagged";
pub(crate) const UNKNOWN_COLLECTION: &str = "Unknown collection";
pub(crate) const NETWORK: &str = "Network";
pub(crate) const PRICE: &str = "Price";
pub(crate) const CHART: &str = "Chart";
pub(crate) const CHART_NOW: &str = "now";
pub(crate) const CHART_LOADING: &str = "Loading the price history…";
pub(crate) const CHART_FAILED: &str =
    "Can't load the price history now. Pick the range to try again.";
pub(crate) const CHART_EMPTY: &str = "There's no price history for this range yet.";
pub(crate) const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

pub(crate) fn span_label(span: Span) -> &'static str {
    match span {
        Span::Day => "1D",
        Span::Week => "1W",
        Span::Month => "1M",
        Span::Year => "1Y",
        Span::All => "All",
    }
}

pub(crate) fn span_period(span: Span) -> &'static str {
    match span {
        Span::Day => "past day",
        Span::Week => "past week",
        Span::Month => "past month",
        Span::Year => "past year",
        Span::All => "all time",
    }
}
pub(crate) const ASSET: &str = "Asset";
pub(crate) const PRICES_OFFLINE: &str = "Prices offline";
pub(crate) const OTHER: &str = "Other";
pub(crate) const CHECKING: &str = "Checking networks…";
pub(crate) const CONNECTED: &str = "Connected";

pub(crate) const NETWORK_STATUS: &str = "Network status";
pub(crate) const NETWORK_STATUS_TEXT: &str = "Balances and history come straight from public servers of each network. Prices come from api.bahaa.io.";
pub(crate) const NETWORK_COLUMNS: [&str; 4] = ["Network", "Balances", "Updated", "History"];
pub(crate) const PRICES: &str = "Prices";
pub(crate) const REACHABLE: &str = "Reachable";
pub(crate) const UNREACHABLE: &str = "Can't reach";
pub(crate) const NOT_CHECKED: &str = "Checking";
pub(crate) const HISTORY_OK: &str = "Readable";
pub(crate) const HISTORY_FAILED: &str = "Can't read now";
pub(crate) const REFRESH_NOW: &str = "Refresh now";

pub(crate) const ACTIVITY: &str = "Activity";
pub(crate) const ACTIVITY_COLUMNS: [&str; 5] = ["When", "Amount", "Network", "With", "Status"];
pub(crate) const NO_ACTIVITY: &str = "No transfers yet";
pub(crate) const NO_MATCHES: &str = "No transfers match these filters";
pub(crate) const SEARCH: &str = "Search";
pub(crate) const SEARCH_ACTIVITY: &str = "Amount, token, network, address or transaction id";
pub(crate) const SEARCH_HOLDINGS: &str = "Token, network or wallet";
pub(crate) const SEARCH_TARGETS: &str = "Token or network";
pub(crate) const SEARCH_RECEIVE: &str = "Address, wallet, network or token";
pub(crate) const RECEIVED: &str = "Received";
pub(crate) const ELSEWHERE: &str = "Sent from another app";
pub(crate) const TRANSFER: &str = "Transfer";
pub(crate) const SENT_TITLE: &str = "Sent";
pub(crate) const RECEIVED_TITLE: &str = "Received";
pub(crate) const ELSEWHERE_TITLE: &str = "Sent from another app";
pub(crate) const STATUS: &str = "Status";
pub(crate) const FROM: &str = "From";
pub(crate) const TO: &str = "To";
pub(crate) const FEE: &str = "Fee";
pub(crate) const MOST_FEE: &str = "Most it can cost";
pub(crate) const MEMO: &str = "Memo";
pub(crate) const TOKEN_FEE: &str = "Token fee";
pub(crate) const SPEED: &str = "Speed";
pub(crate) const WAIT: &str = "Wait";
pub(crate) const COMPARED: &str = "Compared with your pick";
pub(crate) const SLOW_SPEED: &str = "Slow";
pub(crate) const NORMAL_SPEED: &str = "Normal";
pub(crate) const FAST_SPEED: &str = "Fast";
pub(crate) const CUSTOM_SPEED: &str = "Custom";
pub(crate) const SET_YOUR_OWN: &str = "set your own fee";
pub(crate) const SAME_PRICE: &str = "same price";
pub(crate) const NO_FASTER: &str = "no faster now";
pub(crate) const JUST_AS_FAST: &str = "just as fast";
pub(crate) const SAME_FEES: &str = "Every speed costs the same right now.";
pub(crate) const SLOW_HELP: &str = "If it waits too long, you can speed it up from Activity.";
pub(crate) const CUSTOM_FEE: &str = "Custom fee";
pub(crate) const USE_THIS_FEE: &str = "Use this fee";
pub(crate) const CUSTOM_RISK: &str = "Developer setting. You set the price yourself: too low and the transfer can wait for hours or days, or never go through; too high and the extra is simply lost. Once sent, it can't be undone.";
pub(crate) const ENTER_FEE: &str = "Type a fee first";
pub(crate) const ARRIVES: &str = "They receive";
pub(crate) const WITHHELD_NOTE: &str =
    "This token keeps a fee from every transfer, so the recipient gets less than you send.";
pub(crate) const TIME: &str = "Time";
pub(crate) const TRANSACTION: &str = "Transaction";
pub(crate) const COPY_ID: &str = "Copy transaction id";
pub(crate) const OPEN_EXPLORER: &str = "Open in explorer";
pub(crate) const SPEED_UP: &str = "Speed up";
pub(crate) const CANCEL_SEND: &str = "Cancel this send";
pub(crate) const WAITING: &str = "Waiting for";
pub(crate) const PENDING_NOTE: &str = "Taking long? Speed up sends it again with a higher fee, and Cancel keeps the money in your wallet. Both show the new fee and the expected wait before you confirm anything.";
pub(crate) const EXPECTED_WAIT: &str = "Expected wait";
pub(crate) const EXTRA_COST: &str = "Extra cost";
pub(crate) const WAS_GOING_TO: &str = "Was going to";
pub(crate) const SPEED_UP_NOTE: &str = "This sends the same transfer again with a higher fee. Only one of the two can go through, so you pay one fee, not two.";
pub(crate) const CANCEL_NOTE: &str = "This replaces your pending transfer with one that keeps the money in your wallet. Only one of the two can go through: if the original confirms first, the cancel fails and costs nothing.";
pub(crate) const ESTIMATE_NOTE: &str =
    "Waits are estimates from what the network asks for right now, not promises.";
pub(crate) const FEW_SECONDS: &str = "a few seconds";
pub(crate) const SLOW: &str = "slow, others pay a higher tip";
pub(crate) const STUCK: &str = "stuck at today's fees";
pub(crate) const SECOND: &str = "second";
pub(crate) const MINUTE: &str = "minute";
pub(crate) const HOUR: &str = "hour";
pub(crate) const DAY: &str = "day";

pub(crate) const SEND: &str = "Send";
pub(crate) const SWAP: &str = "Swap";
pub(crate) const PICK_SWAP_SOURCE: &str = "Pick what to swap.";
pub(crate) const NOTHING_TO_SWAP: &str = "There is nothing to swap yet. Receive some coins first.";
pub(crate) const PICK_SWAP_TARGET: &str =
    "Pick what you want to receive. It arrives in this wallet.";
pub(crate) const NO_TARGETS: &str = "This wallet has nothing else to swap to.";
pub(crate) const TARGET_COLUMNS: [&str; 2] = ["Asset", "Network"];
pub(crate) const ROUTE_COLUMNS: [&str; 6] = [
    "Provider",
    "You receive",
    "Value",
    "All costs",
    "Wait",
    "Held by",
];
pub(crate) const FIND_ROUTES: &str = "Find routes";
pub(crate) const REVIEW_BEST: &str = "Review the best route";
pub(crate) const NEW_ROUTES: &str = "Find new routes";
pub(crate) const OTHER_ROUTES: &str = "Other routes";
pub(crate) const NO_ROUTES: &str = "No provider can swap these assets right now.";
pub(crate) const ROUTES_OLD: &str =
    "These prices are older than 30 seconds. Find new routes before you continue.";
pub(crate) const ROUTES_PICK: &str =
    "Routes are ranked by what you receive after every cost. Pick any of them.";
pub(crate) const PROVIDER: &str = "Provider";
pub(crate) const YOU_SEND: &str = "You send";
pub(crate) const YOU_RECEIVE: &str = "You receive";
pub(crate) const RATE: &str = "Rate";
pub(crate) const DEPOSIT_TO: &str = "Deposit to";
pub(crate) const SWAP_CONTRACT: &str = "Swap contract";
pub(crate) const APPROVAL: &str = "Approval";
pub(crate) const TRANSACTIONS: &str = "Transactions";
pub(crate) const APPROVAL_TITLE: &str = "Approval";
pub(crate) const ORDER_TITLE: &str = "Swap order";
pub(crate) const VIEW_ORDER: &str = "View order";
pub(crate) const KEPT_ASIDE: &str = "Coins of 10,000 sats or less stay in this wallet. On a Taproot address they often carry Ordinals or Runes, and spending them would give those away.";
pub(crate) const ORDER_NOTE: &str = "A signed order is not a transaction: nothing leaves your wallet until a solver fills it, and an order that expires takes nothing.";
pub(crate) const ORDER: &str = "Order";
pub(crate) const SIGNED_ORDER: &str = "you sign an order that solvers fill at your minimum or better within 30 minutes, no network fee for the swap itself";
pub(crate) const ALLOWED: &str = "Allowed";
pub(crate) const APPROVED: &str = "Approved";
pub(crate) const SWAP_TO: &str = "To";
pub(crate) const SENDING_DEPOSIT: &str = "Sending your deposit…";
pub(crate) const VIEW_DEPOSIT: &str = "View the deposit";
pub(crate) const NO_PRICE: &str = "There is no market price to compare this route with.";
pub(crate) const HELD_NOBODY: &str = "nobody";
pub(crate) const HELD_CONTRACT: &str = "a contract";
pub(crate) const HELD_PROVIDER: &str = "the provider";
pub(crate) const HELD_ISSUER: &str = "the issuer";
pub(crate) const SWAP_BEST: &str = "best";
pub(crate) const REFUSED_ROUTE: &str = "refused";
pub(crate) const SWAP_NOW: &str = "Swap now";
pub(crate) const SWAP_ALL: &str = "Swap everything";
pub(crate) const SLOW_SHORT: &str = "slow";
pub(crate) const STUCK_SHORT: &str = "stuck";
pub(crate) const AMOUNT: &str = "Amount";
pub(crate) const SEND_ALL: &str = "Send everything";
pub(crate) const REVIEW: &str = "Review";
pub(crate) const QUOTE: &str = "Quote";
pub(crate) const CONFIRM: &str = "Confirm";
pub(crate) const NEW_QUOTE: &str = "Get a new quote";
pub(crate) const CONFIRM_TITLE: &str = "Confirm with your password";
pub(crate) const SEND_NOW: &str = "Send";
pub(crate) const SENDING: &str = "Sending…";
pub(crate) const VIEW_TRANSFER: &str = "View transfer";
pub(crate) const DONE: &str = "Done";
pub(crate) const QUOTING: &str = "Getting a fee quote…";
pub(crate) const TRY_AGAIN: &str = "Try again";
pub(crate) const QUOTE_EXPIRED: &str = "The fee quote expired, review the new one";
pub(crate) const PICK_SOURCE: &str = "Choose what to send";
pub(crate) const NOTHING_TO_SEND: &str =
    "Nothing to send yet. Receive coins first, then send them from here.";
pub(crate) const ENTER_RECIPIENT: &str = "Enter who to send to";
pub(crate) const LOOKING_UP: &str = "Looking up this name…";
pub(crate) const STILL_LOOKING: &str = "Wait until the name is looked up";
pub(crate) const NAME_MOVED: &str =
    "This name now points to another address. Go back and review the transfer again.";
pub(crate) const UNKNOWN_ACCOUNT: &str = "This account is not in the wallet anymore";
pub(crate) const UNKNOWN_ASSET: &str = "This asset is not known to the wallet";
pub(crate) const MEMO_NOT_HERE: &str = "This network takes no memo for this asset";
pub(crate) const MEMO_INVALID: &str = "A memo is up to 120 characters of plain text";
pub(crate) const AMOUNT_COMMA: &str = "Use a dot for decimals, without thousands separators";
pub(crate) const AMOUNT_ZERO: &str = "Send more than zero";

pub(crate) const RECEIVE: &str = "Receive";
pub(crate) const PICK_TARGET: &str = "Choose where to receive";
pub(crate) const RECEIVE_COLUMNS: [&str; 2] = ["Network", "Address"];
pub(crate) const BALANCE: &str = "Balance";
pub(crate) const SEND_COLUMNS: [&str; 4] = ["Asset", "Network", "Amount", "Value"];
pub(crate) const SPAM: &str = "Spam";
pub(crate) const HIDE: &str = "Hide";
pub(crate) const QUOTE_GONE: &str = "This quote has expired. Get a new one to send.";
pub(crate) const AMOUNT_OPTIONAL: &str = "Amount (optional)";
pub(crate) const MEMO_OPTIONAL: &str = "Memo (optional)";
pub(crate) const COPY_ADDRESS: &str = "Copy address";
pub(crate) const COPIED: &str = "Copied, the clipboard clears in 30 seconds";

pub(crate) const CONTACTS: &str = "Contacts";
pub(crate) const CONTACT_COLUMNS: [&str; 3] = ["Name", "Network", "Address"];
pub(crate) const NO_CONTACTS: &str = "No contacts yet";
pub(crate) const ADD_CONTACT: &str = "Add contact";
pub(crate) const NEW_CONTACT: &str = "New contact";
pub(crate) const EDIT_CONTACT: &str = "Edit contact";
pub(crate) const NAME: &str = "Name";
pub(crate) const YOUR_NAME: &str = "Your name";
pub(crate) const POINTS_TO: &str = "Points to";
pub(crate) const NOTHING_YET: &str = "No address yet";
pub(crate) const RENEW_BY: &str = "Renew by";
pub(crate) const LINK_HERE: &str = "Link to this wallet";
pub(crate) const LINK_ELSEWHERE: &str = "Link to another address";
pub(crate) const UNLINK: &str = "Unlink";
pub(crate) const RENEW: &str = "Renew";
pub(crate) const LINK_TO_TEXT: &str = "The name will point to this address, so payments sent to the name go there. The name itself stays in this wallet.";
pub(crate) const LINK_TO_OWN_TEXT: &str = "The name will point to this account, so payments sent to the name go there. That account signs the change too, so it must be one of yours. The name itself stays in this wallet.";
pub(crate) const NOT_YOURS: &str = "Use one of your own accounts, it signs this change too";
pub(crate) const BOTH_SIGN: &str =
    "Both accounts sign this change: the one holding the name and the one it will point to.";
pub(crate) const SET_PRIMARY: &str = "Set as my primary name";
pub(crate) const PRIMARY_OF: &str = "Primary name of";
pub(crate) const HELD_BY: &str = "Held by";
pub(crate) const EXPIRES: &str = "Expires";
pub(crate) const YOUR_NAMES: &str = "Your names";
pub(crate) const NAMES_TEXT: &str = "Type a name one of your accounts holds, like alice.eth, alice.base.eth, alice.bnb, alice.sns or alice.ton, to see where it points and change it.";
pub(crate) const LOOK_UP: &str = "Look it up";
pub(crate) const FINDING_NAME: &str = "Looking up the name…";
pub(crate) const POINTS_ELSEWHERE: &str = "On some networks this name points somewhere else or nowhere. Linking it sets every network this wallet knows.";
pub(crate) const NOT_HELD: &str =
    "None of your accounts holds this name, so only its holder can change where it points.";
pub(crate) const PRIMARY_NOTE: &str =
    "Wallets and apps that show names will show this one for the account.";
pub(crate) const TWO_STEPS: &str =
    "This takes two transactions: one for Ethereum and one for every other network.";
pub(crate) const NOTHING: &str = "Nothing";
pub(crate) const POINTS_NOW: &str = "Points to now";
pub(crate) const WILL_POINT: &str = "Will point to";
pub(crate) const ATTACHED: &str = "Sent to the name";
pub(crate) const CHECKING_NAME: &str = "Checking the change with the name's own contract…";
pub(crate) const NAME_CHANGE_TITLE: &str = "Name change";
pub(crate) const NAMES: &str = "Names";
pub(crate) const LOOK_UP_NAMES: &str = "Show the names behind addresses";
pub(crate) const ADDRESS: &str = "Address";
pub(crate) const PICK_NETWORK: &str = "Choose a network";
pub(crate) const SAVE: &str = "Save";
pub(crate) const DELETE: &str = "Delete";
pub(crate) const CONTACT_SAVED: &str = "Contact saved";
pub(crate) const CONTACT_REMOVED: &str = "Contact deleted";

pub(crate) const SETTINGS: &str = "Settings";
pub(crate) const VERSION: &str = "Version";
pub(crate) const CURRENCY: &str = "Currency";
pub(crate) const AUTO_LOCK: &str = "Lock after";
pub(crate) const NETWORKS: &str = "Networks";
pub(crate) const SHOW_TESTNETS: &str = "Show test networks";
pub(crate) const WALLET_COLUMNS: [&str; 2] = ["Wallet", "Type"];
pub(crate) const NO_WALLETS: &str = "No wallets yet";
pub(crate) const TOKENS: &str = "Tokens";
pub(crate) const CHANGE_PASSWORD: &str = "Change password";
pub(crate) const LOCK_NOW: &str = "Lock now";
pub(crate) const SECURITY: &str = "Security";
pub(crate) const APP: &str = "App";

pub(crate) const WALLET: &str = "Wallet";
pub(crate) const KIND: &str = "Type";
pub(crate) const ACCOUNT_COLUMNS: [&str; 3] = ["Account", "Family", "Address"];
pub(crate) const SAVE_NAME: &str = "Save name";
pub(crate) const SAVED: &str = "Saved";
pub(crate) const ADD_ACCOUNT: &str = "Add account";
pub(crate) const TON_CONTRACT: &str = "TON contract";
pub(crate) const W5: &str = "W5 (current)";
pub(crate) const V4R2: &str = "V4R2 (older)";
pub(crate) const SOLANA_PATH: &str = "Solana path";
pub(crate) const PATH_BIP44_CHANGE: &str = "Phantom, Solflare";
pub(crate) const PATH_BIP44: &str = "Trust Wallet";
pub(crate) const BITCOIN_TYPE: &str = "Bitcoin addresses";
pub(crate) const LEGACY: &str = "Legacy (1…)";
pub(crate) const NESTED_SEGWIT: &str = "Nested SegWit (3…)";
pub(crate) const NATIVE_SEGWIT: &str = "Native SegWit (bc1q)";
pub(crate) const TAPROOT: &str = "Taproot (bc1p)";
pub(crate) const LEGACY_UNCOMPRESSED: &str = "Legacy, uncompressed key (1…)";
pub(crate) const SHOW_PHRASE: &str = "Show recovery phrase";
pub(crate) const SHOW_KEY: &str = "Show private key";
pub(crate) const PRIVACY: &str = "Privacy";
pub(crate) const HIDE_BALANCES: &str = "Hide balances";
pub(crate) const HIDDEN: &str = "••••";
pub(crate) const UPDATES: &str = "Updates";
pub(crate) const CHECK_UPDATES: &str = "Check for updates";
pub(crate) const DEVELOPER: &str = "Developer";
pub(crate) const DEVELOPER_TEXT: &str =
    "For people who build or test. These options show more detail and never touch your keys.";
pub(crate) const DEVELOPER_MODE: &str = "Developer mode";
pub(crate) const FEE_DETAILS: &str = "Fee details when sending";
pub(crate) const DATA_FOLDER: &str = "Data folder";
pub(crate) const REMOVE_WALLET: &str = "Remove wallet";
pub(crate) const REVEAL_TEXT: &str =
    "Anyone who sees this can take your funds. Make sure no one is watching.";
pub(crate) const REMOVE_WATCH_TEXT: &str =
    "The wallet leaves this device. It only watched an address, so you can add it again any time.";
pub(crate) const REMOVE_TEXT: &str = "The wallet leaves this device. You can only bring it back with its recovery phrase, so make sure you have it.";
pub(crate) const WALLET_REMOVED: &str = "Wallet removed";

pub(crate) const ADD_TOKEN: &str = "Add token";
pub(crate) const ADD_TOKEN_TEXT: &str =
    "Paste the token's contract address. The wallet reads its name and decimals from the network.";
pub(crate) const CONTRACT: &str = "Contract address";
pub(crate) const ADD: &str = "Add";
pub(crate) const TOKEN_COLUMNS: [&str; 4] = ["Symbol", "Name", "Network", "Contract"];
pub(crate) const NO_TOKENS: &str = "No added tokens";
pub(crate) const TOKEN_REMOVED: &str = "Token removed";

pub(crate) const LINK_INVALID: &str = "This payment link is broken";
pub(crate) const LINK_UNSUPPORTED: &str = "This kind of payment link is not supported";
pub(crate) const LINK_UNKNOWN_TOKEN: &str = "This payment link asks for a token you have not added";
pub(crate) const LINK_UNKNOWN_NETWORK: &str =
    "This payment link is for a network the wallet does not have";

pub(crate) fn direction(direction: Direction) -> &'static str {
    match direction {
        Direction::All => ALL_WALLETS,
        Direction::Received => RECEIVED,
        Direction::Sent => SENT_TITLE,
    }
}

pub(crate) fn prices(status: Status) -> &'static str {
    match status {
        Status::Idle => "Not needed yet",
        Status::Live => "Live",
        Status::Polling => "Updating every 30 seconds",
        Status::Offline => "Offline",
    }
}

pub(crate) fn network_problem(network: &str, problem: &str) -> String {
    format!("{network}: {problem}")
}

pub(crate) fn history_problem(network: &str, problem: &str) -> String {
    format!("{network} history: {problem}")
}

pub(crate) fn tab(tab: Tab) -> &'static str {
    match tab {
        Tab::Portfolio => PORTFOLIO,
        Tab::Activity => ACTIVITY,
        Tab::Send => SEND,
        Tab::Swap => SWAP,
        Tab::Receive => RECEIVE,
        Tab::Contacts => CONTACTS,
        Tab::Settings => SETTINGS,
    }
}

pub(crate) const CONNECTIONS: &str = "Connections";
pub(crate) const CONNECT_APP: &str = "Connect an app";
pub(crate) const CONNECT_APP_TEXT: &str =
    "In the app, choose TON Connect, then “Copy link”, and paste the link here.";
pub(crate) const LINK: &str = "Link";
pub(crate) const PASTE_LINK: &str = "Paste the app's link first";
pub(crate) const CONNECT: &str = "Connect";
pub(crate) const DECLINE: &str = "Decline";
pub(crate) const DECLINED: &str = "Declined";
pub(crate) const WEBSITE: &str = "Website";
pub(crate) const ASKS_FOR: &str = "Asks for";
pub(crate) const YOUR_ADDRESS: &str = "Your address";
pub(crate) const ADDRESS_AND_PROOF: &str = "Your address and a sign-in signature";
pub(crate) const ACCOUNT: &str = "Account";
pub(crate) const CONNECT_NOTE: &str = "The app will see this account's address and can ask you to approve transfers and signatures. Nothing is signed without your password.";
pub(crate) const INVITE_GONE: &str = "This request has expired. Copy a new link from the app.";
pub(crate) const CONNECTED_APPS: &str = "Connected apps";
pub(crate) const APP_COLUMNS: [&str; 4] = ["App", "Website", "Account", "Connected"];
pub(crate) const NO_APPS: &str = "No apps are connected yet.";
pub(crate) const CONNECTED_AT: &str = "Connected";
pub(crate) const DISCONNECT: &str = "Disconnect";
pub(crate) const OPEN_WEBSITE: &str = "Open the website";
pub(crate) const APP_GONE: &str = "This app is no longer connected.";
pub(crate) const REQUESTS: &str = "Waiting requests";
pub(crate) const REQUEST_COLUMNS: [&str; 3] = ["App", "Request", "Time left"];
pub(crate) const NO_REQUESTS: &str = "No requests are waiting.";
pub(crate) const REQUEST_GONE: &str =
    "This request is no longer waiting. It was answered, or it expired.";
pub(crate) const CHECKING_REQUEST: &str = "Checking the request…";
pub(crate) const CHECK_AGAIN: &str = "Check again";
pub(crate) const APPROVE: &str = "Approve";
pub(crate) const SIGN_NOW: &str = "Sign";
pub(crate) const APPROVE_TITLE: &str = "Approve with your password";
pub(crate) const TIME_LEFT: &str = "Time left";
pub(crate) const MESSAGE_COLUMNS: [&str; 3] = ["To", "Amount", "What it does"];
pub(crate) const PAID_BY_RELAYER: &str = "Paid by the app's relayer";
pub(crate) const RELAYER_NOTE: &str = "The app's relayer sends this for you and pays the network fee. The coins and tokens listed here still leave your account.";
pub(crate) const DEPLOYS_NOTE: &str = "A message here creates a new contract.";
pub(crate) const CALLS_NOTE: &str = "Some messages are contract calls the wallet can't read. They can do anything the contract allows.";
pub(crate) const SIGN_DATA_NOTE: &str = "A signature isn't a transfer, but the app can use it as your agreement to something. Sign only what you understand.";
pub(crate) const REVIEW_OLD: &str = "These details are out of date. Check again before approving.";
pub(crate) const TEXT_KIND: &str = "Text";
pub(crate) const BINARY_KIND: &str = "Binary data";
pub(crate) const CELL_KIND: &str = "TON cell";
pub(crate) const SCHEMA: &str = "Schema";
pub(crate) const SIZE: &str = "Size";
pub(crate) const SENDS_COINS: &str = "Sends coins";
pub(crate) const CONTRACT_CALL: &str = "Contract call";
pub(crate) const UNLINKS_NAME: &str = "Unlinks a TON name from its address";
pub(crate) const UNKNOWN_TOKEN: &str = "Moves a token the wallet can't check";
pub(crate) const UNKNOWN_NFT: &str = "Moves an NFT the wallet can't check";
pub(crate) const AN_APP: &str = "an app";

pub(crate) fn sentence(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

pub(crate) fn error(err: &EngineError) -> String {
    sentence(&err.to_string())
}

pub(crate) fn minutes_ago(minutes: u64) -> String {
    format!("{minutes} min ago")
}

pub(crate) fn hours_ago(hours: u64) -> String {
    format!("{hours} h ago")
}

pub(crate) fn minutes(minutes: u16) -> String {
    format!("{minutes} min")
}

pub(crate) fn wallet(position: usize) -> String {
    format!("Wallet {position}")
}

pub(crate) fn left_out(count: usize) -> String {
    if count == 1 {
        "1 watch-only wallet is left out of this total. Pick it above to see it.".to_owned()
    } else {
        format!("{count} watch-only wallets are left out of this total. Pick one above to see it.")
    }
}

pub(crate) fn account(index: u32) -> String {
    format!("Account {}", u64::from(index) + 1)
}

pub(crate) fn multi_chain(words: u8, passphrase: bool) -> String {
    if passphrase {
        format!("Multi-chain, {words} words, with passphrase")
    } else {
        format!("Multi-chain, {words} words")
    }
}

pub(crate) fn ton_wallet(contract: TonContract) -> String {
    match contract {
        TonContract::W5 => "TON wallet (W5)".to_owned(),
        TonContract::V4R2 => "TON wallet (V4R2)".to_owned(),
    }
}

pub(crate) fn looks_multi_chain(words: usize) -> String {
    format!("A multi-chain recovery phrase, {words} words")
}

pub(crate) fn word_number(position: usize) -> String {
    format!("Word #{position}")
}

pub(crate) fn word_mismatch(position: usize) -> String {
    format!("Word #{position} doesn't match, check your note")
}

pub(crate) fn coin_title(name: &str, symbol: &str) -> String {
    format!("{name} ({symbol})")
}

pub(crate) fn with_name(value: &str, name: &str) -> String {
    format!("{value} ({name})")
}

pub(crate) fn with_staked(amount: &str, staked: &str) -> String {
    format!("{amount} + {staked} staked")
}

pub(crate) fn with_value(amount: &str, value: &str) -> String {
    format!("{amount} ≈ {value}")
}

pub(crate) fn changed(before: &str, after: &str) -> String {
    format!("{before} → {after}")
}

pub(crate) fn duration(count: u64, unit: &str) -> String {
    if count == 1 {
        format!("1 {unit}")
    } else {
        format!("{count} {unit}s")
    }
}

pub(crate) fn about(span: &str) -> String {
    format!("about {span}")
}

pub(crate) fn more_than(span: &str) -> String {
    format!("more than {span}")
}

pub(crate) fn rate_label(unit: RateUnit) -> &'static str {
    match unit {
        RateUnit::SatPerVbyte | RateUnit::MicroLamports => "Fee rate",
        RateUnit::Gwei => "Fee limit",
    }
}

pub(crate) fn rate_unit(unit: RateUnit) -> &'static str {
    match unit {
        RateUnit::SatPerVbyte => "sat/vB",
        RateUnit::Gwei => "gwei",
        RateUnit::MicroLamports => "micro-lamports/CU",
    }
}

pub(crate) fn at_most(fee: &str) -> String {
    format!("at most {fee}")
}

pub(crate) fn owner(wallet: &str, account: &str) -> String {
    format!("{wallet} · {account}")
}

pub(crate) fn send_title(symbol: &str) -> String {
    format!("Send {symbol}")
}

pub(crate) fn receive_title(network: &str) -> String {
    format!("Receive on {network}")
}

pub(crate) fn valid_address(network: &str) -> String {
    format!("A valid {network} address")
}

pub(crate) fn to_help(family: ChainFamily) -> String {
    let example = match family {
        ChainFamily::Ton => "name.ton",
        ChainFamily::Solana => "name.sns",
        ChainFamily::Bitcoin => "₿name@domain.com",
        ChainFamily::Evm | ChainFamily::Tron => "name.eth",
    };
    format!("An address, or a name like {example}")
}

fn name_service(service: NameService) -> &'static str {
    match service {
        NameService::Ens => "ENS",
        NameService::TonDns => "TON DNS",
        NameService::Sns => "SNS",
        NameService::SpaceId => "SPACE ID",
        NameService::Unstoppable => "Unstoppable Domains",
        NameService::Bip353 => "BIP 353",
    }
}

pub(crate) fn name_points(service: NameService, address: &str) -> String {
    format!("{} name for {address}", name_service(service))
}

pub(crate) fn name_via(name: &str, service: NameService) -> String {
    format!("{name} via {}", name_service(service))
}

pub(crate) fn link_title(name: &str) -> String {
    format!("Link {name}")
}

pub(crate) fn unlink_title(name: &str) -> String {
    format!("Unlink {name}")
}

pub(crate) fn renew_title(name: &str) -> String {
    format!("Renew {name}")
}

pub(crate) fn primary_title(name: &str) -> String {
    format!("Make {name} your primary name")
}

pub(crate) fn returned_note(amount: &str) -> String {
    format!("The name's contract sends back what it doesn't use of the {amount}.")
}

pub(crate) fn stays_note(amount: &str) -> String {
    format!("The {amount} stays on the name's contract and pays for keeping it on the network.")
}

pub(crate) fn renews_note(name: &str, until: &str) -> String {
    format!("This also renews {name} until {until}. A .ton name must be renewed once a year.")
}

pub(crate) fn link_sent(name: &str) -> String {
    format!("Sent. {name} changes once the network confirms it.")
}

pub(crate) fn name_change(name: &str) -> String {
    format!("Changes {name}")
}

pub(crate) fn named_address(name: &str) -> String {
    format!("{name} points to this address")
}

pub(crate) fn known_address(name: &str) -> String {
    format!("{name}, from your contacts")
}

pub(crate) fn own_address(wallet: &str) -> String {
    format!("Your own {wallet}")
}

pub(crate) fn approx(value: &str) -> String {
    format!("≈ {value}")
}

pub(crate) fn too_much(balance: &str) -> String {
    format!("More than you have ({balance})")
}

pub(crate) fn spam_hidden(count: usize) -> String {
    match count {
        1 => "1 flagged transfer is hidden".to_owned(),
        many => format!("{many} flagged transfers are hidden"),
    }
}

pub(crate) fn no_funds(symbol: &str) -> String {
    format!("No account here holds {symbol}")
}

pub(crate) fn quote_left(seconds: u64) -> String {
    if seconds == 0 {
        "expired".to_owned()
    } else {
        format!("valid for {seconds} s")
    }
}

pub(crate) fn replace_title(how: Replace) -> &'static str {
    match how {
        Replace::SpeedUp => "Speed up the send",
        Replace::Cancel => "Cancel the send",
    }
}

pub(crate) fn side(asset: &str, network: &str, owner: &str) -> String {
    format!("{asset} · {network} · {owner}")
}

pub(crate) fn found(shown: usize, total: usize) -> String {
    format!("{shown} of {total}")
}

pub(crate) fn nothing_matches(typed: &str) -> String {
    format!("Nothing matches \u{201c}{typed}\u{201d}")
}

pub(crate) fn on_network(owner: &str, network: &str) -> String {
    format!("{owner} on {network}")
}

pub(crate) fn everything(coin: bool, exact: bool) -> &'static str {
    match (coin, exact) {
        (false, _) => "Your whole balance",
        (true, true) => "Everything after the network fee",
        (true, false) => "Your whole balance, less the network fee",
    }
}

pub(crate) fn at_least(expected: &str, minimum: &str) -> String {
    format!("{expected} · at least {minimum}")
}

pub(crate) fn best(provider: &str) -> String {
    format!("{provider} · {SWAP_BEST}")
}

pub(crate) fn unavailable(provider: &str, reason: &str) -> String {
    format!("{provider}: {}", sentence(reason))
}

pub(crate) fn held_by(method: Method) -> &'static str {
    match (method, method.custody()) {
        (Method::Issuer, _) => HELD_ISSUER,
        (_, Custody::Nobody) => HELD_NOBODY,
        (_, Custody::Escrow) => HELD_CONTRACT,
        (_, Custody::Provider) => HELD_PROVIDER,
    }
}

pub(crate) fn custody(method: Method, provider: &str) -> String {
    if method == Method::Issuer {
        return format!("{provider} · the coin's issuer burns it here and mints it there");
    }
    match method.custody() {
        Custody::Nobody => {
            format!("{provider} · the swap happens in one transaction, nobody holds your money")
        }
        Custody::Escrow => {
            format!("{provider} · its contract holds your money for a few seconds")
        }
        Custody::Provider => format!(
            "{provider} · it holds your money until it pays out, and refunds you if it fails"
        ),
    }
}

pub(crate) fn sending(amount: &str, value: &str, from: &str) -> String {
    format!("{amount} ≈ {value} from {from}")
}

pub(crate) fn receiving(expected: &str, value: &str, minimum: &str, to: &str) -> String {
    format!("{expected} ≈ {value} · at least {minimum}, to {to}")
}

pub(crate) fn rate(sold: &str, bought: &str, market: Option<&str>) -> String {
    match market {
        Some(market) => format!("1 {sold} = {bought} · {market}"),
        None => format!("1 {sold} = {bought}"),
    }
}

pub(crate) fn market(below: bool, percent: &str) -> String {
    if below {
        format!("{percent} below market value")
    } else {
        format!("{percent} above market value")
    }
}

pub(crate) fn cost_kind(kind: CostKind) -> &'static str {
    match kind {
        CostKind::NetworkFee => "Network fee",
        CostKind::ProviderFee => "Provider fee",
        CostKind::PoolFee => "Pool fee",
    }
}

pub(crate) fn charged(amount: &str, charged: Charged) -> String {
    match charged {
        Charged::Extra => format!("{amount}, paid from your balance"),
        Charged::InQuote => format!("{amount}, included in the rate"),
    }
}

pub(crate) fn after_deposit(wait: &str) -> String {
    format!("{wait}, after your deposit confirms")
}

pub(crate) fn costs(value: &str, percent: &str) -> String {
    format!("{value} · {percent}")
}

pub(crate) fn swap_title(amount: &str, bought: &str, network: &str) -> String {
    format!("Swap {amount} to {bought} on {network}")
}

pub(crate) fn swap_headline(sold: &str, bought: &str) -> String {
    format!("{sold} → {bought}")
}

pub(crate) fn route_caution(caution: swap::Caution, percent: impl Fn(u32) -> String) -> String {
    match caution {
        swap::Caution::BelowMarket(bps) => format!(
            "You get {} less than the market value of what you send.",
            percent(bps)
        ),
        swap::Caution::CostlyFees(bps) => {
            format!("Network fees are {} of what you send.", percent(bps))
        }
        swap::Caution::Unpriced => NO_PRICE.to_owned(),
    }
}

pub(crate) fn refusal(refusal: Refusal, percent: impl Fn(u32) -> String) -> String {
    match refusal {
        Refusal::BelowMarket(bps) => format!("{REFUSED_ROUTE}: {} below market", percent(bps)),
        Refusal::Inconsistent => format!("{REFUSED_ROUTE}: the quote doesn't add up"),
    }
}

pub(crate) fn approval_line(amount: &str) -> String {
    format!("lets the swap contract take exactly {amount}, all of it used by this swap")
}

pub(crate) fn order_approval(amount: &str) -> String {
    format!("lets CoW Swap take exactly {amount} when a solver fills your order")
}

pub(crate) fn order_transactions(approvals: usize) -> String {
    match approvals {
        0 => "none, you only sign the order".to_owned(),
        1 => "1: an approval, then you sign the order".to_owned(),
        count => format!("{count}: clears an older approval, approves, then you sign the order"),
    }
}

pub(crate) fn transactions(count: usize) -> String {
    match count {
        1 => "1: the swap".to_owned(),
        2 => "2: an approval, then the swap".to_owned(),
        _ => format!("{count}: clears an older approval, approves, then swaps"),
    }
}

pub(crate) fn checked_note(sold: &str, minimum: &str) -> String {
    format!(
        "Checked before signing: exactly {sold} leaves this wallet, at least {minimum} arrives, and nothing else moves."
    )
}

pub(crate) fn checked_deposit(sold: &str) -> String {
    format!("Checked before signing: exactly {sold} leaves this wallet and nothing else moves.")
}

pub(crate) fn pool_note(symbol: &str) -> String {
    format!(
        "If the price drops below the minimum before the swap confirms, it fails and your {symbol} stays in your wallet."
    )
}

pub(crate) fn approved_for(party: &str) -> String {
    format!("Approval for {party}")
}

pub(crate) fn exactly(amount: &str) -> String {
    format!("exactly {amount}")
}

pub(crate) fn issuer_note(provider: &str, symbol: &str, network: &str) -> String {
    format!(
        "{provider} burns your {symbol} here and mints it to your account on {network}. A burn can't be undone, so nothing is refunded."
    )
}

pub(crate) fn refund_note(provider: &str, symbol: &str) -> String {
    format!("If {provider} can't finish the swap, it sends your {symbol} back to this wallet.")
}

pub(crate) fn provider_of(swap: &SwapRecord) -> &'static str {
    Provider::from_key(&swap.provider).map_or("the provider", Provider::name)
}

pub(crate) fn swap_status(swap: &SwapRecord) -> String {
    let provider = provider_of(swap);
    match &swap.status {
        SwapStatus::Waiting => format!("Waiting for {provider}"),
        SwapStatus::Received => "Deposit received".to_owned(),
        SwapStatus::Swapping => "Swapping".to_owned(),
        SwapStatus::Done => "Done".to_owned(),
        SwapStatus::Refunded => "Refunded".to_owned(),
        SwapStatus::Failed(reason) => format!("Failed: {reason}"),
        SwapStatus::Unanswered => format!("No answer from {provider}"),
    }
}

pub(crate) fn unanswered_note(provider: &str, symbol: &str, network: &str) -> String {
    format!(
        "{provider} didn't report on this swap for a day, so the wallet stopped asking. Your {symbol} balance on {network} shows whether it arrived."
    )
}

pub(crate) fn swap_unanswered(provider: &str, sold: &str) -> String {
    format!("No answer from {provider} about your swap of {sold}")
}

pub(crate) fn swap_done(sold: &str, bought: &str) -> String {
    format!("Swap done: {sold} to {bought}")
}

pub(crate) fn swap_refunded(sold: &str) -> String {
    format!("Swap refunded: {sold} is on its way back")
}

pub(crate) fn swap_failed(sold: &str) -> String {
    format!("The swap of {sold} failed")
}

pub(crate) fn swapped_to(bought: &str, network: &str) -> String {
    format!("Swap to {bought} on {network}")
}

pub(crate) fn replace_note(how: Replace) -> &'static str {
    match how {
        Replace::SpeedUp => SPEED_UP_NOTE,
        Replace::Cancel => CANCEL_NOTE,
    }
}

pub(crate) fn receive_note(network: &str) -> String {
    format!("Only send {network} assets to this address.")
}

pub(crate) fn received(amount: &str, network: &str) -> String {
    format!("Received {amount} on {network}")
}

pub(crate) fn confirmed(amount: &str) -> String {
    format!("{amount} sent and confirmed")
}

pub(crate) fn failed(amount: &str, reason: &str) -> String {
    format!("Sending {amount} failed: {reason}")
}

pub(crate) fn dropped(amount: &str) -> String {
    format!("Sending {amount} was dropped by the network")
}

pub(crate) fn nfts_loading(networks: &[String]) -> String {
    format!("Still reading NFTs on {}.", named(networks))
}

pub(crate) fn nfts_problem(networks: &[String]) -> String {
    format!(
        "Can't read NFTs on {} right now. The last list is shown.",
        named(networks)
    )
}

pub(crate) fn nfts_capped(networks: &[String]) -> String {
    format!("Only the first 256 NFTs on {} are listed.", named(networks))
}

pub(crate) fn nft_kind(kind: NftKind) -> &'static str {
    match kind {
        NftKind::Erc721 => "ERC-721 NFT",
        NftKind::Erc1155 => "ERC-1155 NFT",
        NftKind::TonItem => "TON NFT",
        NftKind::SolanaToken => "Solana NFT",
        NftKind::SolanaProgrammable => "Programmable Solana NFT",
        NftKind::SolanaCore => "Core Solana NFT",
        NftKind::SolanaCompressed => "Compressed Solana NFT",
    }
}

pub(crate) fn lock_short(lock: Lock) -> &'static str {
    match lock {
        Lock::Soulbound => "Bound",
        Lock::Frozen => "Frozen",
        Lock::Listed => "On sale",
        Lock::Unsupported => "Can't send",
    }
}

pub(crate) fn lock_reason(lock: Lock) -> &'static str {
    match lock {
        Lock::Soulbound => "Bound to its owner, it can't be sent",
        Lock::Frozen => "Frozen or staked, it can't be sent until it's released",
        Lock::Listed => "Listed for sale, cancel the listing to send it",
        Lock::Unsupported => "This wallet can't send it yet, its transfer is too large",
    }
}

pub(crate) fn fake_reason(fake: &Fake) -> String {
    match fake {
        Fake::Copies(name) => format!("Hidden, its name copies {name}"),
        Fake::WebAddress => "Hidden, it names a website, a common scam".to_owned(),
        Fake::Bait => "Hidden, it promises a reward, a common scam".to_owned(),
    }
}

pub(crate) const SHOWN_BY_YOU: &str = "Shown, you chose to show it";
pub(crate) const HIDDEN_BY_YOU: &str = "Hidden, you chose to hide it";
pub(crate) const SHOWN_KNOWN: &str = "Shown, from a known collection";
pub(crate) const HIDDEN_FLAGGED: &str = "Hidden, flagged as fake or spam";
pub(crate) const HIDDEN_UNKNOWN: &str = "Hidden, not from a known collection";

pub(crate) fn held_count(count: &str) -> String {
    format!("×{count}")
}

pub(crate) fn hidden_choice(count: usize) -> String {
    format!("{HIDDEN_NFTS} ({count})")
}

pub(crate) fn nft_arrived(name: &str) -> String {
    format!("New NFT: {name}")
}

pub(crate) fn nfts_arrived(count: usize) -> String {
    format!("{count} new NFTs")
}

pub(crate) fn nft_count(count: usize) -> String {
    match count {
        1 => "1 NFT".to_owned(),
        count => format!("{count} NFTs"),
    }
}

pub(crate) const NFT_GONE: &str = "This NFT is no longer in this wallet.";
pub(crate) const NFT_RECEIVED_TITLE: &str = "NFT received";
pub(crate) const FOUND: &str = "Found";
pub(crate) const OPEN_NFT: &str = "Open the NFT";
pub(crate) const HIDDEN_NFT_ROW: &str = "Hidden NFT";
pub(crate) const NFT_FOUND_NOTE: &str = "The wallet noticed this NFT when it checked your NFTs, so the time is when it was found, not the moment it arrived.";
pub(crate) const COPY_NFT_ID: &str = "Copy NFT id";

fn named(networks: &[String]) -> String {
    match networks {
        [one] => one.clone(),
        [one, two] => format!("{one} and {two}"),
        many => format!("{} networks", many.len()),
    }
}

pub(crate) fn unreachable(networks: &[String]) -> String {
    format!("Can't reach {}", named(networks))
}

pub(crate) fn loading(networks: &[String]) -> String {
    format!("Loading {}…", named(networks))
}

pub(crate) fn total_pending(networks: &[String]) -> String {
    format!(
        "Still loading {}. The total isn't final yet.",
        named(networks)
    )
}

pub(crate) fn history_pending(networks: &[String]) -> String {
    format!("Still reading the history of {}.", named(networks))
}

pub(crate) fn hidden_amount(symbol: &str) -> String {
    format!("{HIDDEN} {symbol}")
}

pub(crate) fn channel(channel: Channel) -> &'static str {
    match channel {
        Channel::Off => "Off",
        Channel::Stable => "Stable",
        Channel::Beta => "Beta",
    }
}

fn family(family: ChainFamily) -> &'static str {
    match family {
        ChainFamily::Evm => EVM_NETWORKS,
        ChainFamily::Tron => TRON,
        ChainFamily::Ton => TON,
        ChainFamily::Solana => SOLANA,
        ChainFamily::Bitcoin => BITCOIN,
    }
}

pub(crate) fn not_an_address(families: &[ChainFamily]) -> String {
    let names: Vec<&str> = families.iter().map(|of| family(*of)).collect();
    let listed = match names.split_last() {
        Some((last, [])) => (*last).to_owned(),
        Some((last, rest)) => format!("{} or {last}", rest.join(", ")),
        None => String::new(),
    };
    format!("This is not an address on {listed}")
}

pub(crate) fn key_wallet(of: ChainFamily) -> String {
    format!("{PRIVATE_KEY}, {}", family(of))
}

pub(crate) fn watch_wallet(of: ChainFamily) -> String {
    format!("{WATCH_ONLY}, {}", family(of))
}

pub(crate) fn watch_hint(of: ChainFamily) -> String {
    format!("An address on {}", family(of))
}

pub(crate) fn key_title(wallet: &str) -> String {
    format!("Private key of {wallet}")
}

pub(crate) fn reveal_title(wallet: &str) -> String {
    format!("Recovery phrase of {wallet}")
}

pub(crate) fn remove_title(wallet: &str) -> String {
    format!("Remove {wallet}?")
}

pub(crate) fn remove_account(index: u32) -> String {
    format!("Remove {}", account(index))
}

pub(crate) fn remove_token(symbol: &str) -> String {
    format!("Remove {symbol}")
}

pub(crate) fn token_added(symbol: &str) -> String {
    format!("Added {symbol}")
}

pub(crate) fn status(status: &SentStatus) -> String {
    match status {
        SentStatus::Sending => SENDING.to_owned(),
        SentStatus::Pending => "Waiting to confirm".to_owned(),
        SentStatus::Confirmed => "Confirmed".to_owned(),
        SentStatus::Failed(reason) => format!("Failed: {reason}"),
        SentStatus::Dropped => "Dropped".to_owned(),
    }
}

pub(crate) fn fee_item(item: &FeeItem) -> String {
    match item {
        FeeItem::Gas { units, .. } => format!("Gas ({units} units)"),
        FeeItem::L1Data => "Ethereum data fee".to_owned(),
        FeeItem::Operator => "Operator fee".to_owned(),
        FeeItem::Bandwidth { bytes } => format!("Bandwidth ({bytes} bytes)"),
        FeeItem::Energy { units } => format!("Energy ({units} units)"),
        FeeItem::Activation => "New account activation".to_owned(),
        FeeItem::Compute { gas } => format!("Compute ({gas} gas)"),
        FeeItem::Storage => "Storage".to_owned(),
        FeeItem::Forwarding => "Forwarding".to_owned(),
        FeeItem::Contracts => "Token contracts".to_owned(),
        FeeItem::Memo => "Memo".to_owned(),
        FeeItem::Signature => "Signature fee".to_owned(),
        FeeItem::Priority { units } => format!("Priority fee ({units} compute units)"),
        FeeItem::Size { vbytes } => format!("Size ({vbytes} vbytes)"),
        FeeItem::Leftover => "Change too small to keep".to_owned(),
    }
}

pub(crate) fn caution(caution: &Caution, ctx: &Ctx<'_>) -> String {
    match caution {
        Caution::LooksLike(known) => {
            let known = ctx
                .data
                .contacts
                .iter()
                .find(|contact| contact.address == *known)
                .map_or_else(|| format::short(&known.to_string()), |contact| contact.name.clone());
            format!("This only looks like {known}: it is a different address. Check every character.")
        }
        Caution::Dust => {
            "A tiny amount like this is often spam, sent to plant a look-alike address in your history."
                .to_owned()
        }
        Caution::DustSender => {
            "This address sent you a tiny amount before. It may be a scam look-alike.".to_owned()
        }
    }
}

pub(crate) fn picked(speed: &str) -> String {
    format!("{speed} ✓")
}

pub(crate) fn under(amount: &str) -> String {
    format!("<{amount}")
}

pub(crate) fn more(amount: &str) -> String {
    format!("{amount} more")
}

pub(crate) fn less(amount: &str) -> String {
    format!("{amount} less")
}

pub(crate) fn sooner(span: &str) -> String {
    format!("{span} sooner")
}

pub(crate) fn later(span: &str) -> String {
    format!("{span} later")
}

pub(crate) fn tradeoff(cost: &str, time: Option<&str>) -> String {
    match time {
        Some(time) => format!("{cost} · {time}"),
        None => cost.to_owned(),
    }
}

pub(crate) fn custom_about(unit: RateUnit) -> &'static str {
    match unit {
        RateUnit::SatPerVbyte => {
            "Set the fee rate yourself, in sat/vB. Bitcoin miners take the transfers that pay the most per byte first."
        }
        RateUnit::Gwei => {
            "Set the priority fee yourself, in gwei. The network's base fee is added on top; this tip decides how soon you're picked."
        }
        RateUnit::MicroLamports => {
            "Set the priority price yourself, in micro-lamports per compute unit. It only matters when Solana is busy."
        }
    }
}

pub(crate) fn today(slow: &str, normal: &str, fast: &str, unit: &str) -> String {
    format!("Today: slow {slow} · normal {normal} · fast {fast} {unit}")
}

pub(crate) fn below_slow(slow: &str, unit: &str) -> String {
    format!("Below today's slow price of {slow} {unit}")
}

pub(crate) fn times_fast(times: &str, fast: &str, unit: &str) -> String {
    format!("{times}× today's fast price of {fast} {unit}")
}

pub(crate) fn connect_title(app: &str) -> String {
    format!("Connect to {app}")
}

pub(crate) fn not_proven(domain: &str) -> String {
    format!(
        "The wallet can't check that this comes from {domain}. Approve only if you opened that app yourself."
    )
}

pub(crate) fn not_offered(items: &[String]) -> String {
    let named: Vec<String> = items.iter().map(|item| format!("“{item}”")).collect();
    format!(
        "It also asked for {}, which this wallet doesn't offer.",
        named.join(", ")
    )
}

pub(crate) fn connected_to(app: &str) -> String {
    format!("Connected to {app}")
}

pub(crate) fn disconnected_from(app: &str) -> String {
    format!("Disconnected from {app}")
}

pub(crate) fn request_arrived(app: &str) -> String {
    format!("{app} sent a request")
}

pub(crate) fn waiting_one(app: &str) -> String {
    format!("{app} is waiting for your approval")
}

pub(crate) fn waiting_many(count: usize) -> String {
    format!("{count} requests from apps are waiting")
}

pub(crate) fn ask_kind(kind: AskKind) -> &'static str {
    match kind {
        AskKind::Send => "Send",
        AskKind::SignMessage => "Sign for a relayer",
        AskKind::SignData => "Sign data",
    }
}

pub(crate) fn ask_title(app: &str, kind: AskKind) -> String {
    match kind {
        AskKind::Send => format!("{app} asks to send"),
        AskKind::SignMessage => format!("{app} asks you to sign for a relayer"),
        AskKind::SignData => format!("{app} asks you to sign"),
    }
}

pub(crate) fn answered(app: &str, sent: bool) -> String {
    if sent {
        format!("Sent for {app}")
    } else {
        format!("Signed for {app}")
    }
}

pub(crate) fn via_app(app: &str) -> String {
    format!("via {app}")
}

pub(crate) fn comment(text: &str) -> String {
    format!("Comment “{text}”")
}

pub(crate) fn moves(what: &str, to: &str) -> String {
    format!("Sends {what} to {to}")
}

pub(crate) const FROM_LINK_NOTE: &str =
    "Filled in from a payment link: check the coin, network, wallet, amount and memo.";

pub(crate) fn plus(first: &str, second: &str) -> String {
    format!("{first} + {second}")
}

pub(crate) const TEXT_CUT_NOTE: &str =
    "The text is too long to show here in full. Sign only if you have read all of it in the app.";

pub(crate) fn of_token(amount: &str, master: &str) -> String {
    format!("{amount} of token {master}")
}

pub(crate) fn points_name(to: &str) -> String {
    format!("Points a TON name to {to}")
}

pub(crate) fn call_op(op: u32) -> String {
    format!("Contract call 0x{op:08x}")
}

pub(crate) fn and_deploys(what: &str) -> String {
    format!("{what}, creates a contract")
}

pub(crate) fn bytes(count: usize) -> String {
    if count == 1 {
        "1 byte".to_owned()
    } else {
        format!("{count} bytes")
    }
}

pub(crate) fn many_messages(count: usize) -> String {
    format!("This request sends {count} messages at once.")
}

pub(crate) fn most_balance(symbol: &str) -> String {
    format!("This uses most of this account's {symbol}.")
}
