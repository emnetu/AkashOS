// The first exam is open for practice. Keep individual cases out of reports.
import { important, replies, overdue, today, kura, weekend, moth } from "./requests.mjs";

export const practiceCases = [
  ["Is there anything high priority in my inbox?", { email: important }],
  ["Who is still waiting for me to write back?", { email: replies }],
  ["Dig out the message from Slow Objects asking for a quote.", { email: ["email-press-embargo"] }],
  ["Which message said the second room might be released?", { email: ["email-venue-headcount"] }],

  ["How much money did advance orders bring in over the past seven days?", { metric: ["metric-revenue"] }],
  ["On average, how many hours a day did I manage to focus last week?", { metric: ["metric-focus"] }],
  ["Give me the percentage of visitors who preordered over the last month.", { metric: ["metric-conversion"] }],

  ["I'd like a curve of daily Moth orders for the last fortnight.", { chart: ["metric-preorders"] }],
  ["Draw a line showing how my nights of sleep have changed lately.", { chart: ["metric-sleep"] }],
  ["Could I see a graph of newsletter readership across three months?", { chart: ["metric-subscribers"] }],

  ["Take me back to Kamakura in pictures.", { media: weekend }],
  ["Let's look through the photos we took at the Tokyo venue.", { media: kura }],
  ["Lay out the whole set of finished lamp photographs.", { media: moth }],

  ["Which things on my to-do list have already slipped past their deadlines?", { todo: overdue }],
  ["What's due before tonight, just the tasks dated today?", { todo: today }],
  ["Find the reminder about Ines's invoice.", { todo: ["todo-invoice-ines"] }],

  ["I need the older studio credentials presentation, not the one for Tokyo.", { file: ["file-studio-deck"] }],
  ["Locate that 24-slide presentation for Moth's debut.", { file: ["file-tokyo-deck"] }],
  ["Can I have the document that shows the layout of Kura Hall?", { file: ["file-kura-floorplan"] }],

  ["Where did I jot down thoughts about Dad's birthday?", { note: ["note-dad-birthday"] }],
  ["Find the words I wrote to welcome everyone on launch night.", { note: ["note-launch-talk"] }],
  ["When am I speaking to our electronics engineer this afternoon?", { agenda: ["event-theo-call"] }],
  ["What date do I fly out to Tokyo?", { agenda: ["event-flight-tokyo"] }],

  ["Before I answer the magazine, bring up their request and our press kit.", {
    email: ["email-press-embargo"], file: ["file-press-kit"],
  }],
  ["I want to review the hinge sketch file together with my design ideas note.", {
    file: ["file-hinge-drawing"], note: ["note-hinge-ideas"],
  }],
  ["Pair our venue walkthrough pictures with the calendar entry for setup.", {
    media: kura, agenda: ["event-kura-setup"],
  }],
];
