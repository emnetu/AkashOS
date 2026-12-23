// The oracle comes from SAMPLE_WORLD, not from search rankings or model output.
function album(name, count) {
  return Array.from({ length: count }, (_, i) => `media-${name}-0${i + 1}`);
}

export const replies = ["email-venue-headcount", "email-brass-delay", "email-press-embargo"];
export const important = [...replies, "email-investor-note"];
export const today = ["todo-headcount", "todo-press-images", "todo-call-dad"];
export const overdue = ["todo-invoice-ines", "todo-passport-photo"];
export const moth = album("moth", 6);
export const kura = album("kura", 4);
export const studies = album("study", 5);
export const weekend = album("kamakura", 3);

export const mailQuery = "Which emails need a reply?";
export const demoQuery = "What needs a reply?";
export const headcountQuery = "Pull up Kenji's email about the final headcount.";
export const deckQuery = "Find the deck we made for the Tokyo launch.";

export const scripted = [
  ["Show me the important emails.", { email: important }],
  [mailQuery, { email: replies }],
  [headcountQuery, { email: ["email-venue-headcount"] }],
  ["What did Theo email me about the late brass hinges?", { email: ["email-brass-delay"] }],
  ["Find Priya's email offering an introduction in Kyoto.", { email: ["email-investor-note"] }],

  ["How many Moth preorders did we get this week?", { metric: ["metric-preorders"] }],
  ["What's our total preorder revenue this month?", { metric: ["metric-revenue"] }],
  ["How many people read our newsletter now?", { metric: ["metric-subscribers"] }],
  ["What's my average sleep in hours this week?", { metric: ["metric-sleep"] }],
  ["Give me the average owner rating out of five.", { metric: ["metric-rating"] }],

  ["Plot site visits over the last month.", { chart: ["metric-visits"] }],
  ["Chart the visit to preorder conversion rate for the past two weeks.", { chart: ["metric-conversion"] }],
  ["Graph my focus time day by day for a week.", { chart: ["metric-focus"] }],
  ["Plot preorders against site visits for the past 30 days.", { chart: ["metric-preorders", "metric-visits"] }],

  ["Show me all six final shots of Moth.", { media: moth }],
  ["Bring up the album from the Kura Hall visit.", { media: kura }],
  ["I want to see the Paper and light studies.", { media: studies }],
  ["Show me our Kamakura weekend photos.", { media: weekend }],

  ["Which tasks are due today, not including overdue ones?", { todo: today }],
  ["What are my overdue todos?", { todo: overdue }],
  ["Find the task to call Dad.", { todo: ["todo-call-dad"] }],
  ["Pull up my task about sending the press images.", { todo: ["todo-press-images"] }],

  [deckQuery, { file: ["file-tokyo-deck"] }],
  ["Open the launch budget spreadsheet.", { file: ["file-launch-budget"] }],
  ["I need both Kura Hall PDFs: the contract and the floor plan.", { file: ["file-kura-contract", "file-kura-floorplan"] }],
  ["Where's the press kit file?", { file: ["file-press-kit"] }],
  ["Get the technical drawing of the hinge.", { file: ["file-hinge-drawing"] }],

  ["Open my notes for the launch talk.", { note: ["note-launch-talk"] }],
  ["Find my note with ideas for the hinge.", { note: ["note-hinge-ideas"] }],
  ["Show the notes I made on the Kura Hall visit.", { note: ["note-kura-visit"] }],
  ["Pull up the pricing note.", { note: ["note-pricing"] }],

  ["When do I check in with Noor today?", { agenda: ["event-noor-checkin"] }],
  ["What's the time of my dentist appointment?", { agenda: ["event-dentist"] }],
  ["Show my flight to Tokyo and the Kura setup on the calendar.", { agenda: ["event-flight-tokyo", "event-kura-setup"] }],
  ["When and where is the Moth launch event?", { agenda: ["event-moth-launch"] }],

  ["Put Kenji's headcount email next to the matching task.", {
    email: ["email-venue-headcount"], todo: ["todo-headcount"],
  }],
  ["Open the Tokyo launch deck alongside my opening words.", {
    file: ["file-tokyo-deck"], note: ["note-launch-talk"],
  }],
  ["Show Theo's message about the delay and our scheduled call.", {
    email: ["email-brass-delay"], agenda: ["event-theo-call"],
  }],
  ["Show Saoirse's email and the final images of Moth.", {
    email: ["email-press-embargo"], media: moth,
  }],
  ["Give me today's tasks and the emails waiting for a reply.", {
    todo: today, email: replies,
  }],
];
