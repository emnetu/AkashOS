//! What everyday words do in a request. This knows English, not the person: names,
//! titles and subjects come from their own things.

use std::{
    collections::{HashMap, HashSet},
    sync::OnceLock,
};

use akash_proto::ItemKind::{self, *};

use super::words::{Gap, Word, slipping, stem};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Sense {
    /// Names a kind of thing outright: "emails".
    Kind(ItemKind),
    /// Names a kind of file, so the format has to match too: "deck".
    Format,
    /// Hints at a kind without insisting: "wrote", "meet".
    Leans(ItemKind),
    /// Something the person has to do: "need to", "should".
    Ought,
    State(State),
    Asks(Asks),
    /// An order for something to be done, which is more than showing.
    Command,
    Shape(Shape),
    Order(Order),
    /// Wants what matters, whatever it is: "what needs my attention".
    Pressing,
    /// Wants what arrived or lapsed: "what did I miss".
    Missed,
    /// Wants what is connected as well: "prep me for".
    Around,
    /// Wants what is connected and not the thing itself: "what goes with".
    Company,
    Not,
    Only,
    All,
    And,
    /// Knowledge about the world, which is not here: "weather".
    Elsewhere,
    /// Points back at something already on the wall: "that one", "his".
    Points(Points),
    /// A noun that says little: "thing", "stuff".
    Vague,
    /// Grammar and politeness.
    Quiet,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum State {
    Reply,
    Unread,
    Important,
    Minor,
    Overdue,
    Due,
    Done,
    Open,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Asks {
    When,
    Where,
    Who,
    Why,
    HowMany,
    HowMuch,
    HowLong,
    /// How long before it starts.
    Until,
    HowBig,
    Doing,
    Contact,
    Attached,
    Goal,
    Average,
    Total,
    Trend,
    Free,
    Else,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Shape {
    Chart,
    Bars,
    Compare,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Order {
    Newest,
    Oldest,
    Soonest,
    First,
    Biggest,
    Smallest,
    Highest,
    Lowest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Points {
    /// "it", "this", "that"
    One,
    /// "those", "them"
    Many,
    /// "he", "her"
    Person,
}

/// Words that belong together are joined with `_`. A word may appear in several rows.
const WORDS: &[(Sense, &str)] = &[
    (
        Sense::Kind(Email),
        "email mail inbox message msg mailbox correspondence e_mail come_in came_in thread exchange",
    ),
    (
        Sense::Kind(Todo),
        "todo task to_do to_dos chore errand checklist reminder to_do_list todo_list task_list deadline
         thing_to_do have_to_do job assignment action_item on_my_list",
    ),
    (
        Sense::Kind(Event),
        "event meeting appointment calendar schedule agenda appt mtg diary itinerary cal
         what_is_on be_at engagement",
    ),
    (
        Sense::Kind(Media),
        "photo picture pic image img photograph snapshot snap shot gallery album video footage
         portrait imagery visuals stills",
    ),
    (Sense::Kind(Note), "note memo jotting journal notebook"),
    (Sense::Kind(File), "file document doc"),
    (
        Sense::Format,
        "deck slide slideshow presentation keynote powerpoint ppt pdf spreadsheet sheet excel
         workbook drawing",
    ),
    (
        Sense::Kind(Metric),
        "metric stat statistic kpi analytics dashboard numbers figures",
    ),
    (
        Sense::Leans(Email),
        "write say ask tell send hear mention offer want contact correspond forward sender
         subject touch reply respond promise newsletter receipt letter request enquiry inquiry
         receive",
    ),
    (
        Sense::Leans(Event),
        "meet call chat visit fly flight attend lunch dinner breakfast coffee session conference
         talk speak trip join plan happen going_on set_up party rehearsal",
    ),
    (
        Sense::Leans(Todo),
        "buy pay renew book promise finish owe",
    ),
    (Sense::Ought, "need_to have_to got_to should must ought supposed_to remember_to"),
    (
        Sense::Leans(File),
        "how_do_i how_to how_do_you edit version attach attachment sign contract agreement budget floor_plan floorplan kit
         manual brochure certificate instruction guideline",
    ),
    (
        Sense::Leans(Note),
        "idea thought thoughts jot scribble speech text list should_be_in must_be_in how_do_i how_to how_do_you observation
         impression reflection musing consider reasoning rationale go_in go_into",
    ),
    (Sense::Leans(Media), "landscape camera close_up closeup spot scene"),
    (Sense::Leans(Metric), "rate percentage percent average total"),
    (
        Sense::State(State::Reply),
        "reply respond response answer unanswered waiting write_back get_back get_back_to
         hear_back rsvp ignore wait_for_me wait_on_me hear_from_me hear_from_us awaiting",
    ),
    (
        Sense::State(State::Unread),
        "unread unopened unseen new get_mail",
    ),
    (
        Sense::State(State::Important),
        "important urgent priority critical crucial pressing essential vital serious matter
         high_priority top_priority not_wait",
    ),
    (
        Sense::State(State::Minor),
        "low_priority unimportant minor trivial can_wait could_wait can_ignore can_i_ignore
         could_i_ignore could_ignore safely_ignore safe_to_ignore can_skip can_i_skip",
    ),
    (
        Sense::State(State::Overdue),
        "overdue late past_due behind let_slip slip lapsed miss_deadline deadline_miss
         behind_schedule let_slide past_their_due past_its_due past_the_due past_their_deadline
         past_its_deadline past_the_deadline past_deadline by_now fail_to failed_to fail_todo",
    ),
    (Sense::State(State::Due), "due deadline"),
    (
        Sense::State(State::Done),
        "done finished completed complete accomplished ticked_off tick_off crossed_off get_done
         wrapped_up",
    ),
    (
        Sense::State(State::Open),
        "open left remaining pending outstanding unfinished incomplete undone still_to_do",
    ),
    (
        Sense::Asks(Asks::When),
        "when what_time what_day what_date which_day time_of time_is what_hour eta by_when
         which_date on_which_day on_what_day date_of",
    ),
    (Sense::Asks(Asks::Where), "where whereabouts"),
    (Sense::Asks(Asks::Who), "who whose whom"),
    (Sense::Asks(Asks::Why), "why how_come reason"),
    (Sense::Asks(Asks::HowMany), "how_many number_of count how_many_of count_of tally"),
    (
        Sense::Asks(Asks::HowMuch),
        "how_much amount_of sum_of what_does_it_cost what_would_it_cost what_did_it_cost what_do_we_charge
         what_do_they_cost what_does_one_cost",
    ),
    (
        Sense::Asks(Asks::HowLong),
        "how_long duration how_far how_much_time",
    ),
    (
        Sense::Asks(Asks::Until),
        "how_much_longer how_much_time_until how_much_time_till how_much_time_before
         how_much_time_left how_long_left
         how_soon how_far_off how_far_away countdown day_to day_until day_till how_long_until
         how_long_till how_long_before how_many_day_until how_many_day_to how_many_day_till
         how_many_day_before how_many_day_left week_until week_to how_many_week_until
         how_many_sleep_until how_many_sleep_till how_many_sleep_to how_many_night_until
         how_many_night_till",
    ),
    (
        Sense::Asks(Asks::HowBig),
        "how_big how_large size",
    ),
    (
        Sense::Asks(Asks::Doing),
        "how_is how_are how_do how_have how_am how_did how_does how_has how_was progress",
    ),
    (
        Sense::Asks(Asks::Contact),
        "email_address address phone_number contact_detail reach get_hold_of get_in_touch",
    ),
    (Sense::Asks(Asks::Attached), "attached attachment attach enclosed"),
    (
        Sense::Asks(Asks::Goal),
        "goal target on_track enough quota on_course how_far_from how_close how_ready how_far_along",
    ),
    (
        Sense::Asks(Asks::Average),
        "average mean typical typically usually avg a_day a_night per_day per_night",
    ),
    (Sense::Asks(Asks::Total), "total altogether overall sum in_all so_far"),
    (
        Sense::Asks(Asks::Trend),
        "trend change grow growth improve worse better rise fall drop climb increase decrease
         decline go_up go_down up_or_down down_or_up dip jump spike direction slow_down
         vary fluctuate move better_or_worse worse_or_better develop evolve shift up_and_down
         ups_and_downs high_and_low",
    ),
    (Sense::Asks(Asks::Free), "free busy available availability"),
    (Sense::Asks(Asks::Else), "else more other another"),
    (
        Sense::Shape(Shape::Chart),
        "chart graph plot history curve over_time visualise visualize progression trajectory
         timeline line pattern",
    ),
    (
        Sense::Shape(Shape::Bars),
        "bar histogram day_by_day by_day by_the_day each_day every_day daily nightly every_night
         night_by_night by_night each_night week_by_week by_week",
    ),
    (
        Sense::Shape(Shape::Compare),
        "compare comparison versus vs against side_by_side affect influence impact correlate
         correlation relationship relate overlay superimpose",
    ),
    (
        Sense::Order(Order::Newest),
        "latest newest recent last most_recent recently lately",
    ),
    (Sense::Order(Order::Oldest), "oldest older old earliest original"),
    (Sense::Order(Order::Soonest), "next upcoming soonest coming_up soon ahead"),
    (Sense::Order(Order::First), "first"),
    (Sense::Order(Order::Biggest), "biggest largest heaviest longest"),
    (Sense::Order(Order::Smallest), "smallest lightest shortest"),
    (
        Sense::Order(Order::Highest),
        "best highest most peak record strongest busiest maximum max top biggest",
    ),
    (
        Sense::Order(Order::Lowest),
        "worst lowest least weakest quietest slowest minimum min poorest",
    ),
    (
        Sense::Pressing,
        "need_me need_my attention on_my_plate worry concern priorities what_matter matter_most
         brief briefing overview digest rundown recap roundup going_on happen start tackle
         look_at_first heads_up good_morning good_afternoon good_evening hello hi hey_there
         on_my_mind status_report know_about do_first first_thing focus_on on_fire highlight
         headline what_is_up what_is_on_my_plate what_is_on_my_mind should_i_know",
    ),
    (
        Sense::Missed,
        "miss catch_up catch_me_up up_to_speed forget while_i_was_away what_is_new",
    ),
    (Sense::Around, "prep prepare ready background context"),
    (
        Sense::Company,
        "go_with goes_with going_with belong_with belongs_with related_to related connected_to
         connected linked_to linked",
    ),
    (
        Sense::Not,
        "not no without except excluding exclude other_than apart_from aside_from besides minus
         never everything_but all_but leave_out not_include skip",
    ),
    (
        Sense::Command,
        "order buy send book call play translate delete remove create add cancel move rename set
         turn draft print share text pay",
    ),
    (Sense::Only, "just only solely purely nothing_else"),
    (
        Sense::All,
        "all every everything whole entire any anything each both full",
    ),
    (
        Sense::And,
        "and or plus also alongside along_with together_with next_to as_well_as then beside",
    ),
    (
        Sense::Elsewhere,
        "weather forecast temperature news directions recipe restaurant movie film song lyrics
         horoscope exchange_rate stock_price instagram facebook twitter tiktok whatsapp google
         netflix spotify youtube linkedin",
    ),
    (Sense::Points(Points::One), "it its this that"),
    (Sense::Points(Points::Many), "those these them they their one ones"),
    (Sense::Points(Points::Person), "he she him her his hers"),
    (
        Sense::Vague,
        "thing stuff item info information detail situation status update issue topic matter
         data bit piece something nothing someone anyone somebody anybody everyone everybody
         person place way kind sort type lot list set group number time version question name
         part amount minute hour matching corresponding relevant word date entry record guy man
         woman lady folks spot copy unpaid single official product",
    ),
    (
        Sense::Quiet,
        "ugh argh uh um erm wow gosh yikes haha
         before_i_forget by_the_way i_was_wondering just_wondering quick_question no_rush
         when_you_can if_you_can if_possible out_of_curiosity
         a an the of to in on at for from by with about as into onto off up down out over under
         is are am be been being was were do does did have has had can could will would shall
         may might i me my mine we our ours you your yours but if so than there here
         please pls plz thanks thank hey ok okay sorry yes yeah hmm oh well right again
         show find get open pull bring give fetch grab see look view display read check dig
         let go come take put keep try help know think remember remind use make like
         find_me show_me look_for looking_for search figure bother
         really very quite super pretty actually currently still yet already now ever even maybe
         perhaps exactly basically quickly quick real kind_of sort_of asap back around between
         through during until while because which what how whether some much many such own
         same else's instead too rather mainly mostly especially particularly recently
         want_to like_to love_to going able trying need must should ought doing us cause
         say write ask tell send hear mention want contact forward touch promise happen edit
         matter thought work start stop finish away look_like coming_in
         good nice great big small little long short whole urgency importance
         who's let's gonna wanna gotta cannot end_up ended_up wind_up turn_out together mark flag label begin commence occur take_place in_front in_front_of
         in_front_of_me whatever whoever whichever sender behind where when who whom whose why
         aren isn wasn weren doesn didn don won haven hasn hadn couldn shouldn wouldn",
    ),
];

/// Shorthand, and what it is short for.
const SHORT: &[(&str, &str)] = &[
    ("tmrw", "tomorrow"),
    ("tmr", "tomorrow"),
    ("tmw", "tomorrow"),
    ("2moro", "tomorrow"),
    ("yday", "yesterday"),
    ("abt", "about"),
    ("u", "you"),
    ("ur", "your"),
    ("b4", "before"),
    ("ppl", "people"),
    ("thx", "thanks"),
    ("eod", "end of day"),
    ("eow", "end of week"),
    ("vid", "video"),
];

/// Verbs that mean something else together, and a plain word for it.
const TOGETHER: &[(&str, &str)] = &[
    ("look after", "care"),
    ("keep putting off", "overdue"),
    ("kept putting off", "overdue"),
    ("been putting off", "overdue"),
    ("keep avoiding", "overdue"),
    ("been avoiding", "overdue"),
    ("supposed to be ready", "due"),
    ("supposed to be done", "due"),
    ("supposed to be finished", "due"),
    ("need to be ready", "due"),
    ("need to be done", "due"),
    ("have to be ready", "due"),
    ("have to be done", "due"),
    ("has to be ready", "due"),
    ("has to be done", "due"),
    ("must be ready", "due"),
    ("must be done", "due"),
    ("expecting something from me", "awaiting"),
    ("want something from me", "awaiting"),
    ("need something from me", "awaiting"),
    ("waiting for something from me", "awaiting"),
    ("bad nights", "sleep"),
    ("bad night", "sleep"),
    ("sleepless nights", "sleep"),
    ("sleepless night", "sleep"),
    ("press pack", "press kit"),
    ("media kit", "press kit"),
    ("set aside", "reserve"),
    ("put aside", "reserve"),
    ("put by", "reserve"),
    ("keep me up", "worry"),
    ("keep me awake", "worry"),
    ("take off", "flight"),
    ("hold up", "delay"),
    ("put off", "delay"),
    ("go live", "launch"),
    ("go on sale", "launch"),
    ("hand back", "return"),
    ("give back", "return"),
    ("bring back", "return"),
    ("get back from", "return"),
    ("back from", "return"),
    ("come back", "return"),
    ("be back", "return"),
    ("fly back", "return"),
    ("left over", "profit"),
    ("mailing list", "subscribers"),
    ("switch on", "lit"),
    ("turn on", "lit"),
    ("been called", "names"),
    ("be called", "names"),
    ("no date", "no due"),
    ("no deadline", "no due"),
    ("without a deadline", "without due"),
    ("without deadline", "without due"),
    ("without date", "without due"),
    ("without a date", "without due"),
    ("middle of the night", "awake"),
    ("bring in", "earn"),
    ("we take in", "we earn"),
    ("advance order", "preorder"),
    ("i bring", "i packing"),
    ("i take with me", "i packing"),
    ("what should i take", "what should i packing"),
    ("put in touch", "introduce"),
    ("sign off", "approve"),
    ("hand luggage", "luggage"),
    ("deep work", "focus"),
    ("turn down", "reject"),
    ("set off", "depart"),
    ("wake up", "sleep"),
    ("people buy", "orders"),
    ("customer buy", "orders"),
    ("people work", "staff"),
    ("how heavy", "how much weigh"),
    ("how tall", "how much height"),
    ("how wide", "how much width"),
    ("how old", "when birthday"),
    ("make on", "profit"),
    ("make per", "profit"),
];

/// Days are read elsewhere, but have to be known here so slips in them can be undone.
const DAYS: &str = "today tonight tomorrow yesterday weekend week month year fortnight quarter
    monday tuesday wednesday thursday friday saturday sunday january february march april june
    july august september october november december since until before after ago past day
    christmas halloween eve";

/// Words that look like a form of something above but stand on their own.
const PLAIN: &str = "opening reading rating setting building reader answers";

/// Everyday words that mean nearly the same.
const ALIKE: &str = "
    invoice bill payment pay fee owe
    quote quotation estimate
    refund reimburse repay
    apology sorry apologise apologize
    announce announcement notice notify notification alert
    complaint complain grievance
    request ask enquiry inquiry
    reserve buffer contingency leftover
    cheap affordable inexpensive
    debt loan borrow lend
    discount coupon voucher
    customs import
    budget cost expense spend spending
    price pricing cost charge
    charge fee invoice bill
    profit margin leftover left
    power electricity energy watt wattage volt
    weight weigh kilo gram
    fit hold seat stand capacity
    money revenue sale sell income earning earn cash turnover finance make
    preorder order sale sell
    contract agreement lease paperwork
    rent landlord lease tenancy
    venue hall location
    deck slide presentation keynote slideshow powerpoint ppt
    spreadsheet sheet excel workbook xlsx csv export
    send post dispatch submit
    talk speech word toast remark say
    opening intro introduction beginning
    idea thought brainstorm concept
    gift present
    birthday bday
    dentist dental teeth tooth
    flight fly airplane airport airline
    trip travel journey getaway vacation holiday
    depart departure leave takeoff flight
    passport visa
    taxi cab
    arrive arrival land landing
    abroad overseas
    travel pack luggage suitcase baggage bag
    pass badge permit ticket
    hotel stay accommodation room lodging lodge inn hostel guesthouse motel
    booking reservation book confirm
    lunch meal food
    dinner meal food supper
    breakfast meal food
    swim exercise workout gym
    garden plant flower vegetable yard
    sea ocean beach coast seaside shore seashore bay wave
    cold chilly freezing
    hillside hill mountain
    path trail walk hike track footpath stroll
    door doorway entrance threshold gate
    shadow shade silhouette
    window pane
    train rail railway station
    car vehicle automobile headlight
    dusk sunset twilight nightfall evening
    dawn sunrise daybreak
    lamp light lantern bulb
    leg foot
    tool equipment gear
    chair stool seat
    glow lit bright shine
    close closeup detail macro
    above overhead aerial top
    off unlit dark
    drawing sketch blueprint schematic diagram
    plan layout map
    floorplan floor plan layout
    press media journalist magazine publicity reporter editor
    article feature story coverage
    guest attendee invitee headcount rsvp attendance visitor
    colleague coworker teammate partner cofounder
    friend mate pal
    boss manager
    kit package pack bundle
    leaflet brochure flyer pamphlet booklet card insert
    manual handbook guide instruction
    office studio workshop workplace
    repair fix mend
    broken break fail failure outage crash down
    defect fault bug problem
    prototype sample trial test
    supplier vendor manufacturer mill factory
    approve approval authorise authorize accept
    delay late behind slow
    ship freight courier delivery send parcel
    arrive delivery ship freight land transit
    parcel package delivery shipment
    receipt purchase
    buy purchase order
    newsletter subscriber reader audience mailing subscription
    subscriber subscribe signup follower reader
    checkout payment cart
    website site web webpage online shop store
    book novel paperback read
    borrow loan library
    author writer
    visit traffic visitor pageview hit
    visit tour walkthrough walkaround
    conversion convert
    sleep rest bed asleep insomnia tired slumber snooze nap awake
    focus concentration productive productivity concentrate
    rating review star satisfaction score feedback satisfy happy happiness
    insurance cover policy
    client customer
    customer owner buyer
    rule guideline principle standard guide
    brand identity style logo voice tone
    care maintenance clean instruction
    interview question
    worry worried anxious anxiety afraid fear stress nervous dread nightmare scare scary frighten terrify
    reject discard drop abandon refuse decline unused
    observation impression reflection
    return back home
    dad father papa
    mum mother mom
    call phone ring talk chat conversation speak
    choose pick select decide opt
    final finish last
    setup install assemble installation
    rehearsal rehearse practise practice
    rehearse talk speech
    launch release debut premiere unveil
    crate box carton
    retailer shop store stockist
    introduce intro introduction connect
    electrician electronics
    tokyo japan
    kyoto japan
    kamakura japan
    investor advisor
    engineer electronics
    photographer photography
    photo picture image shot snap photographer photograph
    company firm business studio agency
    expensive costly
    water plant
    study studies experiment
    test try attempt experiment
    grey gray
    colour color
    hallway hall corridor
    crowd audience
    expect await
";

/// A verb and its noun, where one does not simply grow out of the other.
const SAME: &str = "
    fly flight
    pay payment
    weigh weight
    choose choice
    sell sale
    think thought
    speak speech
    sing song
    lose loss
    give gift
    lend loan
    prove proof
    decide decision
    respond response
    advise advice
    long length
    high height
    wide width
    deep depth
";

/// The first word takes in the others, but not the other way round: a trip has flights,
/// and a flight is not always a trip.
const WIDER: &str = "
    business revenue preorder visit
    shop preorder revenue
    health sleep
    wellbeing sleep focus
    trip flight pack hotel
    travel flight pack hotel
    family dad mum
    people headcount guest yes
    rehearsal talk speech
    guest yes
    party launch opening
    celebration launch birthday party
    parent dad mum
    buyer order preorder
    relative family dad mum
    doctor dentist health
    medical dentist health
    journalist press
    reader subscriber
    personal home
    private home
    house home
    household home
    domestic home
    paperwork contract invoice receipt
    legal contract
    finances revenue budget invoice
    design drawing
    rate rating
    lighting lamp light
";

/// What people who make software write that no dictionary has. A slip is not what it is.
const COMPUTING: &str = "
    readme changelog tokio serde async github gitlab docker webhook webhooks backend frontend
    localhost localstorage cert certs tls ssl ssh dns oauth sso prs repo repos config configs env
    json yaml toml xml html css svg png tsx jsx sql sqlite postgres redis graphql websocket
    websockets api apis cli gui cron scheduler standup subagent subagents worktree worktrees
    linter linting mypy pytest eslint npm pnpm yarn wasm regex regexes enum enums struct structs
    middleware dockerfile makefile favicon tooltip tooltips dropdown navbar signup logout
    timeout timeouts refactor refactoring deploys redeploy rollback rollbacks stacktrace stderr
    stdout stdin mcp llm llms ide vscode todos wifi app apps
";

/// What is done with a thing, how much of it there is, and how it is. None of these says which
/// thing is meant, so an answer need not explain them.
const ASIDE: &str = "
    accept admit advise affect afford agree aim allow announce appear apply argue arrange arrive
    assume avoid become became begin begun belong blame bother break bring bought brought calculate
    carry catch caught cause celebrate choose chose claim collect complain concern confirm consider
    contain continue contribute convince cope count cover cross deal decide define depend describe
    deserve differ discuss draw drew dread dredge drive drop earn encourage enjoy ensure exist
    expect explain express face fall fell feel felt fetch fill flip follow gain gather guess hand
    handle hate held hide hire hit hold hope hurt identify imagine improve include indicate inform intend
    introduce involve judge keep kept land last lay lead learn led lie list listen live locate lose
    lost lying manage mean meant measure meet met mind nag notice obtain occur overlook own owe
    pass perform persuade pick place plan point practice practise prefer prevent produce promise
    propose prove provide quit raise rank reach react realise realize receive recommend recover
    reduce refer reflect refuse regard regret reject relate rely remain repeat replace represent
    require reread rest result resolve reveal rise sat saw seek seem seen sell serve settle shape
    share sit skip solve sold sort sound spend spent spread stand stay steal stick stuck struggle
    succeed suffer suggest suit summarise summarize suppose surprise surround swear taken talk
    taught teach tend throw trace treat trust understand understood wander warn wash waste watch
    weigh welcome win wish wonder worry worth
    afternoon almost altogether average beneath beyond couple dozen double evening fewer half hour
    inside less midday midnight moment morning nearly night noon once outside per percentage
    portion proportion rate ratio several share single size third times total triple twice within
    zero remaining spare extra whole entire
    able alone angry anxious available awful beautiful blank brief broken calm certain cheap clear
    clever common complicated comfortable confused cool correct crazy current curious dangerous deep
    different difficult dirty disappointed dull eager early easy elegant empty entire exact excellent
    excited expensive fair fake famous fancy fast favorite favourite final fine foolish free fresh
    friendly full funny general gentle glad gorgeous grateful handy happy hard harsh heavy helpful
    high honest horrible huge ill impossible interesting itself large late lazy likely lonely loud
    lovely low lucky mad massive modern myself narrow nasty nearby neat nervous normal obvious odd
    official old ordinary ourselves perfect personal pleasant plenty poor popular possible precious
    pretty private promising proper proud rare ready recent relevant rich ridiculous rough rude sad
    safe scary serious sharp short shy sick silly similar simple slight smart soft special specific
    strange strong stupid sudden suitable sure surprising tall terrible thick thin tidy tight tiny
    tired tough true typical ugly unhappy untouched unusual upset useful useless usual valuable
    warm weak weird wet wide wild wobbly wonderful wooden worse worst wrong yourself
    advice case choice decision description explanation idea matter opinion point problem question
    reason selection story subject thought trouble
";

pub(crate) struct Lexicon {
    /// Keyed by the word as written, or words joined by a space.
    exact: HashMap<String, Vec<Sense>>,
    stems: HashMap<String, Vec<Sense>>,
    /// Every word used in a row that joins several.
    joined: HashSet<String>,
    alike: HashMap<String, Vec<String>>,
    same: HashMap<String, String>,
    /// The words of those rows, as written.
    likened: HashSet<&'static str>,
    /// Ordinary English, so a word that is spelled right is left alone.
    english: HashSet<&'static str>,
    aside: HashSet<String>,
}

/// The longest run of words that means something together.
const LONGEST: usize = 5;

pub(crate) fn lexicon() -> &'static Lexicon {
    static LEXICON: OnceLock<Lexicon> = OnceLock::new();
    LEXICON.get_or_init(|| {
        let mut exact: HashMap<String, Vec<Sense>> = HashMap::new();
        let mut stems: HashMap<String, Vec<Sense>> = HashMap::new();
        let mut joined = HashSet::new();
        for (sense, words) in WORDS {
            for word in words.split_whitespace() {
                let parts: Vec<_> = word.split('_').collect();
                if parts.len() > 1 {
                    joined.extend(parts.iter().map(|p| (*p).to_owned()));
                }
                let add = |map: &mut HashMap<String, Vec<Sense>>, key: String| {
                    let senses = map.entry(key).or_default();
                    if !senses.contains(sense) {
                        senses.push(*sense);
                    }
                };
                add(&mut exact, parts.join(" "));
                // "Pressing" is urgent, but "press" is not. Other forms are understood only
                // of words listed in their plain form.
                // Words such as "them" have no other forms: "theme" is none.
                let plain = |p: &&str| !p.ends_with("ing") && !p.ends_with("ed");
                if parts.iter().all(plain) && !matches!(sense, Sense::Points(_)) {
                    let stemmed: Vec<_> = parts.iter().map(|p| stem(p)).collect();
                    add(&mut stems, stemmed.join(" "));
                }
            }
        }
        for word in PLAIN.split_whitespace() {
            exact.insert(word.into(), vec![]);
        }
        for day in DAYS.split_whitespace() {
            exact
                .entry(day.into())
                .or_insert_with(|| vec![Sense::Vague]);
        }
        let mut alike: HashMap<String, Vec<String>> = HashMap::new();
        for line in ALIKE.lines() {
            let group: Vec<_> = line.split_whitespace().map(stem).collect();
            for word in &group {
                let others = group.iter().filter(|w| *w != word).cloned();
                alike.entry(word.clone()).or_default().extend(others);
            }
        }
        for line in WIDER.lines() {
            let mut words = line.split_whitespace().map(stem);
            if let Some(wide) = words.next() {
                alike.entry(wide).or_default().extend(words);
            }
        }
        let mut same = HashMap::new();
        for line in SAME.lines() {
            if let [verb, noun] = line
                .split_whitespace()
                .map(stem)
                .collect::<Vec<_>>()
                .as_slice()
            {
                same.insert(verb.clone(), noun.clone());
                same.insert(noun.clone(), verb.clone());
            }
        }
        Lexicon {
            exact,
            same,
            stems,
            joined,
            alike,
            likened: ALIKE
                .split_whitespace()
                .chain(WIDER.split_whitespace())
                .collect(),
            english: include_str!("english.txt")
                .split_whitespace()
                .chain(COMPUTING.split_whitespace())
                .collect(),
            aside: ASIDE.split_whitespace().map(stem).collect(),
        }
    })
}

/// Ways to read a word as another with an ending on its way: the word itself, and how
/// much of the ending is still to come. "Growi" is "grow", "hittin" is "hit".
fn endings(typed: &str) -> impl Iterator<Item = (String, &'static str)> {
    const ENDINGS: &[&str] = &[
        "s", "es", "ing", "ed", "er", "ers", "ation", "ion", "ment", "ments", "ally", "ness",
    ];
    (3..typed.len())
        .filter(|n| typed.is_char_boundary(*n))
        .flat_map(move |n| {
            let (base, rest) = typed.split_at(n);
            let doubled = base.chars().next_back() == rest.chars().next();
            let once = rest.char_indices().nth(1).map_or("", |(at, _)| &rest[at..]);
            let all = ENDINGS.iter().flat_map(move |ending| {
                let whole = ending.strip_prefix(rest);
                let twice = ending
                    .strip_prefix(once)
                    .filter(|_| doubled && !once.is_empty());
                let same = whole.map(|left| [(base.to_owned(), left), (format!("{base}e"), left)]);
                let twice = twice.map(|left| [(base.to_owned(), left)]);
                same.into_iter()
                    .flatten()
                    .chain(twice.into_iter().flatten())
            });
            all.collect::<Vec<_>>()
        })
}

impl Lexicon {
    /// What the words at the start of `words` do, taking as many together as possible.
    pub fn senses(&self, words: &[Word]) -> Option<(usize, &[Sense])> {
        for n in (1..=LONGEST.min(words.len())).rev() {
            let join = |form: fn(&Word) -> &str| {
                let parts: Vec<_> = words[..n].iter().map(form).collect();
                parts.join(" ")
            };
            let found = self.exact.get(&join(|w| &w.text)).or_else(|| {
                let plural = words[0].text.strip_suffix('s').filter(|_| n == 1);
                plural
                    .and_then(|one| self.exact.get(one))
                    .or_else(|| self.stems.get(&join(|w| &w.stem)))
            });
            if let Some(senses) = found {
                return (!senses.is_empty()).then_some((n, senses));
            }
        }
        None
    }

    pub fn short(&self, word: &str) -> Option<&'static str> {
        SHORT
            .iter()
            .find(|(s, _)| *s == word)
            .map(|(_, long)| *long)
    }

    /// One plain word for the words at the start of `words`, and how many it stands for.
    pub fn plain(&self, words: &[Word]) -> Option<(usize, &'static str)> {
        TOGETHER.iter().find_map(|(said, plain)| {
            let n = said.split(' ').count();
            // "Sign it off"
            if let ([first, it, last, ..], Some((a, b))) = (words, said.split_once(' '))
                && matches!(it.text.as_str(), "it" | "them")
                && !b.contains(' ')
                && matches!(b, "off" | "back" | "down" | "aside")
                && (first.text == a || first.stem == a)
                && last.text == b
            {
                return Some((3, *plain));
            }
            let run = words.get(..n)?;
            let same = said.split(' ').zip(run).enumerate().all(|(i, (s, word))| {
                (i == 0 || word.gap == Gap::Space) && (word.text == s || word.stem == s)
            });
            same.then_some((n, *plain))
        })
    }

    /// The noun of a verb, or the verb of a noun: "flight" for "fly".
    pub fn same(&self, stem: &str) -> Option<&String> {
        self.same.get(stem)
    }

    pub fn alike(&self, stem: &str) -> &[String] {
        self.alike.get(stem).map_or(&[], Vec::as_slice)
    }

    pub fn knows(&self, word: &str) -> bool {
        self.exact.contains_key(word)
            || self.stems.contains_key(&stem(word))
            || self.joined.contains(word)
    }

    pub fn english(&self, word: &str) -> bool {
        let one = word.strip_suffix('s').unwrap_or(word);
        self.english.contains(word) || self.english.contains(one)
    }

    /// Whether this only says what is done with a thing or how it is, and not which one it is.
    pub fn aside(&self, word: &str) -> bool {
        self.aside.contains(&stem(word))
    }

    pub fn exact(&self, word: &str) -> Option<&[Sense]> {
        self.exact.get(word).map(Vec::as_slice)
    }

    /// Whether this is a whole word, rather than the beginning of one.
    pub fn writes(&self, word: &str) -> bool {
        let plain = |word: &str| {
            self.exact.contains_key(word)
                || self.joined.contains(word)
                || self.likened.contains(word)
                || self.english(word)
        };
        plain(word) || endings(word).any(|(base, rest)| rest.is_empty() && plain(&base))
    }

    /// Whether any known word begins like this, or is on its way to an ending.
    pub fn starts(&self, typed: &str) -> bool {
        self.plain_words().any(|word| word.starts_with(typed))
            || endings(typed).any(|(base, _)| self.writes(&base))
    }

    /// Whether this looks like a slip on the way to a word.
    pub fn slipping(&self, typed: &str) -> bool {
        self.plain_words().any(|word| slipping(typed, word))
    }

    fn plain_words(&self) -> impl Iterator<Item = &str> {
        let own = self.words().map(|(word, _)| word);
        own.chain(self.likened.iter().copied())
    }

    /// Weekdays, months, "tomorrow" and the like.
    pub fn days(&self) -> impl Iterator<Item = &'static str> {
        DAYS.split_whitespace()
    }

    /// The word this one is, without an ending that is still being typed.
    pub fn base(&self, typed: &str) -> Option<String> {
        let plain = |word: &str| self.exact.contains_key(word) || self.likened.contains(word);
        endings(typed)
            .map(|(base, _)| base)
            .find(|base| plain(base))
    }

    /// Single words, for finishing or correcting what someone is typing.
    pub fn words(&self) -> impl Iterator<Item = (&str, &[Sense])> {
        self.exact
            .iter()
            .filter(|(word, _)| !word.contains(' '))
            .map(|(word, senses)| (word.as_str(), senses.as_slice()))
    }
}
