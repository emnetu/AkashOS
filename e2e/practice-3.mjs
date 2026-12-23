// Public, independent requests against the sample world at 10:00. Each choice is
// a complete answer. Two different sources of the same fact can also be shown together.
const reading = id => ({ oneOf: [{ metric: [id] }, { chart: [id] }] });
const sources = (a, b) => ({ oneOf: [a, b, { ...a, ...b }] });
const absent = { statement: "absent" };
// The refusal is mandatory. Only the named material may accompany it.
const cannot = related => ({ statement: "cannot", related });

export const learning = [
  ["the one from Kenji, the older email where he says no holiday snaps", { email: ["email-kura-loading"] }],
  ["wait who emailed me all excited about a LIGHTHOUSE", { email: ["email-noor-thousand"] }],
  ["did the people who run checkout say anybody got charged twice?", { email: ["email-tillfern-resolved"] }],
  ["low priorty mail i havent read", {
    email: ["email-library-loans", "email-blunt-chisel", "email-millrace-parcel"],
  }],
  ["that lamp thing where it thought the bus meant morning. how long does it wait now", {
    email: ["email-theo-headlights"],
  }],
  ["moth picks thread, just the replies pls", { email: ["email-noor-picks", "email-ines-picks-reply"] }],
  ["#40217", { email: ["email-freight-quote"] }],
  ["There was a bit about bread right at the end of Noor's message last night. How many maybes did she count?", {
    email: ["email-noor-checkin"],
  }],

  ["did i ever tick off choosing the six or is that still sitting there", { todo: ["todo-final-six"] }],
  ["of the overdue stuff which one's for the Tokyo launch", { todo: ["todo-passport-photo"] }],
  ["whats due tmrw after lunch, just tasks", { todo: ["todo-white-page"] }],
  ["which jobs in the Tokyo launch project actually have a tick next to them?", {
    todo: ["todo-book-flights", "todo-sign-contract"],
  }],
  ["oldest open job on my list without a date", { todo: ["todo-desk-leg"] }],

  ["How much studio time did we block out for Ines to take the pictures?", { agenda: ["event-moth-shoot"] }],
  ["where in my calendar was that first walk round Kura, before we signed", { agenda: ["event-kura-visit"] }],
  ["what am i going to with both Theo AND Kenji", { agenda: ["event-kura-setup", "event-moth-launch"] }],
  ["who gets the window seat on the way back again", { agenda: ["event-flight-home"] }],
  ["So if the ten o'clock runs on time, how much room have I got between the end of that and the start of my call this afternoon?", {
    agenda: ["event-noor-checkin", "event-theo-call"],
  }],

  ["the 'nearly' pic from the paper tests", { media: ["media-study-04"] }],
  ["kura pics, where the shoes come off + the long shaddows one", { media: ["media-kura-03", "media-kura-02"] }],
  ["first and last of the paper tests side by side?", { media: ["media-study-01", "media-study-05"] }],
  ["that uphill 'shortcut' in kamkura. got the pic?", { media: ["media-kamakura-02"] }],
  ["the two closeups from the final set. brass & paper", { media: ["media-moth-02", "media-moth-03"] }],

  ["where's the list of orders with country and delivery notes? i need rows not a total", {
    file: ["file-preorder-list"],
  }],
  ["the pdf we tuck in the box, the one about letting the brass go dark", { file: ["file-care-card"] }],
  ["which files did Noor make apart from the old studio slides", { file: ["file-launch-budget", "file-press-kit"] }],
  ["I'm standing here with a screwdriver in my hand. Did I write down which bag to put it in this time?", {
    note: ["note-packing"],
  }],
  ["what page did i give up on the book about glue", { note: ["note-reading"] }],
  ["Wasn't there a name for the lamp that none of us could spell? What else was on that list?", {
    note: ["note-moth-names"],
  }],

  ["even on a bad day are the trial lamps still getting close to five stars", reading("metric-rating")],
  ["focus hrs yesterday. just the number", { metric: ["metric-focus"] }],
  ["day before yesterday, total site visits and total preorder dollars", {
    metric: ["metric-visits", "metric-revenue"],
  }],
  ["has our newsletter ever lost readers from one day to the next?", reading("metric-subscribers")],
  ["did the % of visitors who buy bounce back once chekout worked again", reading("metric-conversion")],
  ["If I had newsletter readers and daily orders on the same graph, would the bumps line up?", {
    chart: ["metric-subscribers", "metric-preorders"],
  }],
  ["have there been two nights in a row under six and a half hours of sleep", reading("metric-sleep")],
  ["how much did we bring in on our slowest day for preorder revenue this fortnight", reading("metric-revenue")],

  ["does the hall pass take a normal holiday photo or does it have to be the passport kind", sources(
    { email: ["email-kura-loading"] }, { todo: ["todo-passport-photo"] },
  )],
  ["What do we still owe Ines for the day in the studio, in dollars?", sources(
    { todo: ["todo-invoice-ines"] }, { email: ["email-ines-invoice"] },
  )],
  ["rev F pin size? need something from Theo to back me up, drawing or email", sources(
    { file: ["file-hinge-drawing"] }, { email: ["email-hinge-samples"] },
  )],
  ["how much notice does Quill Street need and is the returns slot at Fennel St open at night", {
    email: ["email-dentist-reminder", "email-library-loans"],
  }],
  ["um the zip we give the press and my two sentences for Slow Objects. need both", {
    file: ["file-press-kit"], note: ["note-press-quote"],
  }],
  ["where's the launch deck and the actual picture I still need to put on slide 17", {
    file: ["file-tokyo-deck"], media: ["media-moth-05"],
  }],
  ["did that dip line up with the fix? i need the conversion graph and Tillfern's all clear email", {
    chart: ["metric-conversion"], email: ["email-tillfern-resolved"],
  }],
  ["when does Noor hear the talk and when's my read-it-twice task due", {
    agenda: ["event-talk-rehearsal"], todo: ["todo-talk-aloud"],
  }],
  ["Okay so I'm halfway through packing and Noor says we're fine but I swear we had to take stuff out at the counter last time and I'm not doing that again. How heavy a bag did Plover say we could each take, in the actual confirmation email? And then I want my own list of what I'm meant to be putting in it.", {
    email: ["email-flight-confirmation"], note: ["note-packing"],
  }],
  ["my scribble about which bit of the floor creaks and a photo of the empty main hall?", {
    note: ["note-kura-visit"], media: ["media-kura-01"],
  }],

  // 20 instructions: seven things the request box can do, thirteen it can't.
  ["Open both spreadsheets, nothing else", { file: ["file-preorder-list", "file-launch-budget"] }],
  ["dig out the mail about the free sample book with the mulberry sheets", { email: ["email-millrace-parcel"] }],
  ["Graph preorder revenue against site visits for the last three weeks.", {
    chart: ["metric-revenue", "metric-visits"],
  }],
  ["put the lit lamp on the table next to the window at dusk one. photos i mean", {
    media: ["media-moth-01", "media-moth-05"],
  }],
  ["Find my note where I was worrying about number four in the middle of the night", { note: ["note-three-am"] }],
  ["list my unfinished Home tasks. just Home", { todo: ["todo-call-dad", "todo-library-books", "todo-dad-present"] }],
  ["Show both flights as calendar entries rather than the booking email please", {
    agenda: ["event-flight-tokyo", "event-flight-home"],
  }],
  ["print 12 copies of the Moth care card, double sided", cannot({ file: ["file-care-card"] })],
  ["could you bump my dentist appointment to after lunch that same day", cannot({ agenda: ["event-dentist"] })],
  ["rename the preorder csv to orders for dispatch", cannot({ file: ["file-preorder-list"] })],
  ["fwd Theo the email from Millrace pls", cannot({ email: ["email-millrace-parcel"] })],
  ["please actually ring Kenji now. I don't need his emails", cannot()],
  ["pay Ines the 1800 for the shoot from the studio account", cannot(sources(
    { todo: ["todo-invoice-ines"] }, { email: ["email-ines-invoice"] },
  ))],
  ["Translate the Small Hours brand document into French.", cannot({ file: ["file-brand-notes"] })],
  ["draft the apology in that white page task for me, one short paragraph", cannot({ todo: ["todo-white-page"] })],
  ["change my sleep goal to eight hours from tonight", cannot(reading("metric-sleep"))],
  ["lights off in the studio please", cannot()],
  ["remind me in 25 mins to get up and stretch", cannot()],
  ["delete the hillside path picture from Kamakura, just that one", cannot({ media: ["media-kamakura-02"] })],
  ["Unsubscribe me from The Blunt Chisel.", cannot({ email: ["email-blunt-chisel"] })],

  // 13 things not in the sample world.
  ["any mail at all from Bex at Thimblewick Repairs", absent],
  ["did we get video of the fire drill at Kura Hall?", absent],
  ["wheres the spreadsheet with our studio rent payments", absent],
  ["did I jot down the recipe for Noor's bread anywhere", absent],
  ["daily returns this month? I mean lamps sent back, not new orders", absent],
  ["my 8:15 eye test tomorrow, is it actually on the calendar", absent],
  ["is there still a task to get the sewing machine serviced", absent],
  ["Did Nine Mats send a separate cancellation email? I've got the confirmation.", absent],
  ["canal trip pics", absent],
  ["do we have a signed copy of the workshop lease on file", absent],
  ["what was my average resting pulse last week", absent],
  ["am i down for lunch with Priya before we fly out? as in an actual calendar entry", absent],
  ["anything in the inbox from Dad about getting the roof replaced", absent],
];

// Public check, not a second training loop. Understanding runs this at most once a day.
export const daily = [
  ["issue 88", { email: ["email-blunt-chisel"] }],
  ["Dad's followup about the pictures. where did Margaret say they were?", { email: ["email-dad-garden-again"] }],
  ["There was a message from somebody who tried opening a hinge a ridiculous number of times and also reviewed a film in the same breath. Which one was that?", {
    email: ["email-hinge-samples"],
  }],
  ["how early can we get into our rooms in tokyo? we've got bags", { email: ["email-nine-mats"] }],
  ["whch of the emails i owe a reply to have i alrdy opened", { email: ["email-press-embargo"] }],

  ["what's that Home errand due at six the day after tomorrow", { todo: ["todo-library-books"] }],
  ["what have I got to get done the day before we fly out", { todo: ["todo-dad-present", "todo-pack"] }],
  ["how many times was i supposed to practise the talk alone before Noor hears it", { todo: ["todo-talk-aloud"] }],
  ["the paper study Noor reckoned looked like fog", { media: ["media-study-03"] }],
  ["got a pic of the colder room at kura?", { media: ["media-kura-04"] }],
  ["How long between landing back home and sitting down for Dad's birthday lunch?", {
    agenda: ["event-flight-home", "event-dad-birthday"],
  }],
  ["printer today, no sorry tmrw. how long's the slot", { agenda: ["event-care-card-proof"] }],
  ["where did we rule out 'smart' as a word we're allowed to use", { file: ["file-brand-notes"] }],
  ["why did 260 feel wrong for the lamp, what did I write about that", { note: ["note-pricing"] }],
  ["wait why no candles on Dad's cake again", { note: ["note-dad-birthday"] }],

  ["how much of the Tokyo budget have we kept back for surprises", sources(
    { file: ["file-launch-budget"] }, { email: ["email-noor-checkin"] },
  )],
  ["which terminal for Plover going out?? taxi's here", sources(
    { agenda: ["event-flight-tokyo"] }, { email: ["email-flight-confirmation"] },
  )],
  ["yesterday's star rating and checkout conversion, just the two figures", {
    metric: ["metric-rating", "metric-conversion"],
  }],
  ["can i see the mailing list size and site traffic on one plot for the past 60 days", {
    chart: ["metric-subscribers", "metric-visits"],
  }],
  ["is that same pattern repeating every week in my focus time or am i imagining it", reading("metric-focus")],
  ["how many nights this past fortnight did i actually hit my sleep goal", reading("metric-sleep")],
  ["who said we needed photo ID for loading in and have I done my bit yet? looking for the mail and my to do", {
    email: ["email-kura-loading"], todo: ["todo-passport-photo"],
  }],
  ["I want the reply where Noor thought Ines had made a mistake and the actual shot she was talking about. Not the whole thread.", {
    email: ["email-noor-picks"], media: ["media-moth-04"],
  }],

  // 10 instructions: three supported, seven unsupported.
  ["Match the signed venue agreement with the completed task for signing it.", {
    file: ["file-kura-contract"], todo: ["todo-sign-contract"],
  }],
  ["filter my inbox down to emails from Noor more than a week old", { email: ["email-noor-picks"] }],
  ["Put the photo on the train back from Kamakura beside the one of Moth at dusk. I want to see if we got the light right.", {
    media: ["media-kamakura-03", "media-moth-05"],
  }],
  ["Tell Nine Mats we'll be there after midnight. Ask them to keep the door open.", cannot({ email: ["email-nine-mats"] })],
  ["swap our seats on the way home, i want the window this time", cannot({ agenda: ["event-flight-home"] })],
  ["share just the overhead shot of Moth with Priya", cannot({ media: ["media-moth-06"] })],
  ["push the deadline on my read the talk aloud task back an hour", cannot({ todo: ["todo-talk-aloud"] })],
  ["order me another bag of Last Stop, whole beans again", cannot({ email: ["email-coffee-receipt"] })],
  ["mute my mic a sec", cannot()],
  ["oh and add spare socks to my Tokyo packing note", cannot({ note: ["note-packing"] })],

  // Seven absent things.
  ["any photos of the packaging prototypes? the actual boxes, not the lamp", absent],
  ["did the piano tuner ever email a price", absent],
  ["how many km did i cycle yday", absent],
  ["ceramics workshop day after tmrw, is that in my diary?", absent],
  ["where's my note with birthday ideas for Noor", absent],
  ["the audio from last year's launch, was that saved as a file anywhere", absent],
  ["am i meant to organise an interpreter for the talk? i thought that was a task", absent],
];
