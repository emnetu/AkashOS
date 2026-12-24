//! Coming back.
//!
//! An interruption keeps a moment: the view, the field, the caret, what was selected and
//! how far everything was scrolled. Going back puts all of it where it was. The focus is
//! back at once, before the view has arrived, so the next key already goes to the right
//! place.

use akash_space::{Rect, Size};
use leptos::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Element, FocusOptions, HtmlElement, HtmlInputElement, HtmlTextAreaElement, Node};

use super::{
    layout::NEAR,
    seen::Seen,
    state::{At, Key, Place, Thing, World},
};

/// Far more than anyone retraces, and still nothing to hold in memory.
const LONGEST: usize = 48;
/// Contents may take a few frames to be there. After this many nobody waits any more.
const PATIENCE: u8 = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    Asked,
    /// Going through what needs someone. However many there are, it is one interruption.
    Needs,
    /// A look at everything.
    Around,
    Opened(Key),
    /// A thing shows something else than before.
    Within,
}

#[derive(Clone, Copy)]
pub struct Trail {
    steps: StoredValue<Vec<Step>, LocalStorage>,
    /// The world is moving the focus, not the person.
    own: StoredValue<bool>,
    /// Rises whenever the focus gets a new goal, so an attempt that is still waiting for
    /// the old one gives up.
    turn: StoredValue<u32>,
    /// The person's last move was with a pointer. The view doesn't follow a click.
    pub by_hand: StoredValue<bool>,
    /// The thing somebody last did something in, and the view they had of it.
    worked: StoredValue<Option<(Key, Seen)>>,
    /// What had the focus when it went to the lines around the world, by a click or a tab.
    /// By the time anyone asks where the person was, it is there already.
    left: StoredValue<Option<Field>, LocalStorage>,
    /// The next step is Help or a visit to what needs someone, begun in a draft.
    from_draft: StoredValue<Option<Field>, LocalStorage>,
}

struct Step {
    why: Why,
    moment: Moment,
    /// Puts back what a thing showed.
    leave: Option<Box<dyn FnOnce()>>,
    /// A search can resume once both the old contents and their focus are back.
    after: Option<Box<dyn FnOnce()>>,
}

impl Step {
    fn take_back(self, world: World) -> bool {
        if let Some(leave) = self.leave {
            leave();
        }
        let restored = self.moment.restore(world, self.why);
        if let Some(after) = self.after {
            after();
        }
        restored
    }
}

impl Trail {
    pub fn new() -> Self {
        Self {
            steps: StoredValue::new_local(Vec::new()),
            own: StoredValue::new(false),
            turn: StoredValue::new(0),
            by_hand: StoredValue::new(false),
            worked: StoredValue::new(None),
            left: StoredValue::new_local(None),
            from_draft: StoredValue::new_local(None),
        }
    }

    /// The focus has left the world, or is in it again.
    pub fn left(&self, world: World, element: Option<HtmlElement>) {
        self.left
            .set_value(element.map(|element| Field::of(world, element)));
    }

    /// Only the interruption opened by this command should lead back into the
    /// asking field. A later answer still takes the place of its question.
    pub fn during_draft(&self, world: World, show: impl FnOnce()) {
        let field = world
            .asking
            .draft_field()
            .map(|field| Field::of(world, field));
        self.from_draft.set_value(field);
        show();
        self.from_draft.set_value(None);
    }

    /// Whether moving focus out of the field is a break from writing.
    pub fn paused(&self) -> bool {
        self.steps
            .with_value(|steps| steps.last().is_some_and(|step| step.moment.draft))
    }

    /// Keeps where someone is, before something else takes over.
    pub fn interrupt(&self, world: World, why: Why) {
        let draft = self.from_draft.try_update_value(Option::take).flatten();
        let going_on = self
            .steps
            .try_update_value(|steps| match (steps.last_mut(), why) {
                (Some(last), _) if last.why == why => true,
                // What was asked for opens. Going back still leads to before the question.
                (Some(last), Why::Opened(_)) if last.why == Why::Asked && draft.is_none() => {
                    last.why = why;
                    true
                }
                _ => false,
            })
            .unwrap_or(false);
        if going_on {
            return;
        }
        let mut here = Moment::here(world);
        if let Some(field) = draft {
            here.field = Some(field);
            here.draft = true;
        }
        self.keep(why, here);
    }

    fn keep(&self, why: Why, moment: Moment) {
        self.steps
            .update_value(|steps| steps.retain(|step| step.why != why));
        self.push(Step {
            why,
            moment,
            leave: None,
            after: None,
        });
    }

    fn push(&self, step: Step) {
        self.steps.update_value(|steps| {
            if steps.len() == LONGEST {
                steps.remove(0);
            }
            steps.push(step);
        });
    }

    /// Keeps where someone is, before a thing shows something else. `leave` puts back what
    /// it showed.
    pub fn step(&self, world: World, leave: impl FnOnce() + 'static) {
        self.push(Step {
            why: Why::Within,
            moment: Moment::here(world),
            leave: Some(Box::new(leave)),
            after: None,
        });
    }

    /// Only when the person actually retraces the step, never if they move on.
    pub fn after_step(&self, after: impl FnOnce() + 'static) {
        self.steps.update_value(|steps| {
            if let Some(step) = steps.last_mut().filter(|step| step.why == Why::Within) {
                step.after = Some(Box::new(after));
            }
        });
    }

    /// Somebody writes or reads in a thing. If they are moved away without having asked
    /// for it, this is the view they get back.
    pub fn works_in(&self, world: World, thing: Key) {
        if !world.view.moving.get_untracked() {
            self.worked.set_value(Some((thing, world.seen())));
        }
    }

    /// Back to before the last interruption. `false` when nothing interrupted.
    pub fn back(&self, world: World) -> bool {
        let at = world.at.get_untracked().thing;
        let step = self.steps.try_update_value(|steps| {
            // Something that is still open but was left by the person's own choice.
            let left = |why: Why| matches!(why, Why::Opened(key) if at != Some(key));
            let last = steps.iter().rposition(|step| !left(step.why))?;
            Some(steps.remove(last))
        });
        step.flatten().is_some_and(|step| step.take_back(world))
    }

    /// Back to before this interruption, wherever someone went during it.
    pub fn back_to(&self, world: World, why: Why) -> bool {
        let step = self.steps.try_update_value(|steps| {
            let at = steps.iter().rposition(|step| step.why == why)?;
            steps.drain(at..).next()
        });
        step.flatten().is_some_and(|step| step.take_back(world))
    }

    /// The same, but only if it leads back into this place and was the last thing to happen.
    pub fn back_into(&self, world: World, why: Why, place: Key) -> bool {
        let leads_there = self.steps.with_value(|steps| {
            steps
                .last()
                .is_some_and(|step| step.why == why && step.moment.at.place == Some(place))
        });
        leads_there && self.back_to(world, why)
    }

    pub fn is(&self, why: Why) -> bool {
        self.steps
            .with_value(|steps| steps.last().is_some_and(|step| step.why == why))
    }

    /// The interruption is over, and nobody goes back by itself.
    pub fn forget(&self, why: Why) -> Option<Moment> {
        self.steps
            .try_update_value(|steps| {
                let at = steps.iter().rposition(|step| step.why == why)?;
                Some(steps.remove(at).moment)
            })
            .flatten()
    }

    /// Someone went somewhere on purpose, so there is nothing left to go back from except
    /// what still stands open.
    pub fn moved_on(&self) {
        self.steps
            .update_value(|steps| steps.retain(|step| matches!(step.why, Why::Opened(_))));
    }

    /// Whether `Esc` ends an interruption in a place, instead of leaving the place.
    pub fn goes_back(&self) -> bool {
        self.steps
            .with_value(|steps| steps.iter().any(|step| !matches!(step.why, Why::Opened(_))))
    }

    /// Whether `Esc` leads back to work in this place. The view someone gets back is only
    /// right as long as nothing there has moved.
    pub fn leads_to(&self, place: Key) -> bool {
        self.steps.with_value(|steps| {
            steps.iter().any(|Step { moment, .. }| {
                moment.at.place == Some(place) && moment.view.camera.zoom > NEAR
            })
        })
    }

    pub fn is_own(&self) -> bool {
        self.own.get_value()
    }

    fn next_turn(&self) -> u32 {
        self.turn
            .try_update_value(|turn| {
                *turn = turn.wrapping_add(1);
                *turn
            })
            .unwrap_or_default()
    }

    /// The person chose what has the focus, so nothing that is still waiting may take it.
    pub fn taken(&self) {
        self.next_turn();
    }

    /// Tries now, and again until what is wanted is there.
    fn focus_soon(self, attempt: impl Fn() -> bool + 'static) {
        let turn = self.next_turn();
        let try_it = move || {
            self.own.set_value(true);
            let done = attempt();
            self.own.set_value(false);
            done
        };
        if try_it() {
            return;
        }
        leptos::task::spawn_local(async move {
            leptos::task::tick().await;
            if self.turn.get_value() == turn && !try_it() {
                self.each_frame(turn, PATIENCE, try_it);
            }
        });
    }

    fn each_frame(self, turn: u32, left: u8, try_it: impl Fn() -> bool + 'static) {
        if left > 0 {
            request_animation_frame(move || {
                if self.turn.get_value() == turn && !try_it() {
                    self.each_frame(turn, left - 1, try_it);
                }
            });
        }
    }
}

/// Where someone was.
#[derive(Clone)]
pub struct Moment {
    at: At,
    view: Seen,
    field: Option<Field>,
    draft: bool,
    /// An open review can move and become a receipt while somebody writes.
    loose: Option<Rect>,
}

impl Moment {
    pub fn here(world: World) -> Self {
        let at = world.at.get_untracked();
        Self {
            at,
            view: world.seen(),
            field: Field::here(world).or_else(|| world.trail.left.get_value()),
            draft: false,
            loose: at
                .thing
                .and_then(|key| world.thing(key))
                .filter(|thing| thing.loose)
                .map(|thing| world.rect(thing)),
        }
    }

    pub fn restore(self, world: World, why: Why) -> bool {
        world.at.set(self.at);
        if self.view.camera.zoom > NEAR {
            let mut view = world.again(&self.view);
            if why == Why::Asked
                && let Some(was) = self.loose
                && let Some(thing) = self.at.thing.and_then(|key| world.thing(key))
            {
                let now = world.rect(thing);
                let sky = world.view.screen();
                let eye = view.eye(sky);
                // Leave a deliberate pan alone. Only follow something that moved
                // out of the saved view, and keep the person's zoom.
                if (was.x, was.y) != (now.x, now.y) && eye.touches(&was) && !eye.holds(&now) {
                    view = view.showing(now, sky, Size::default(), view.zoom);
                }
                // The old decision button went away with the review.
                if was.w != now.w
                    && self
                        .field
                        .as_ref()
                        .is_none_or(|field| !field.element.is_connected())
                {
                    world.travel(view);
                    world.fill(thing);
                    into(world, thing);
                    return true;
                }
            }
            world.travel(view);
        } else {
            world.travel_out(self.at.place);
        }
        self.restore_focus(world);
        true
    }

    fn restore_focus(self, world: World) {
        let at = self.at;
        world.at.set(at);
        if let Some(thing) = at.thing.and_then(|key| world.thing(key)) {
            world.fill(thing);
        }
        world.trail.focus_soon(move || match &self.field {
            // Outside of a thing nothing has a name to find it by.
            Some(field) if at.thing.is_none() && !field.element.is_connected() => {
                stand_at(world, at)
            }
            Some(field) => field.restore(world, at.thing),
            None => stand_at(world, at),
        });
    }
}

/// A hand has gone so far out that the short forms take over. The caret waits where it was.
pub fn went_far(world: World) {
    let at = world.at.get_untracked();
    if let Some(place) = world.in_view() {
        match world.view.about() {
            Some(pointer) => world.far.leave(world, place, pointer),
            None => world.far.hold(world, place),
        }
    }
    // Whoever looks around while asking is still asking.
    if world.asking.is_open() {
        world.at.set(At {
            place: at.place,
            thing: None,
        });
        return;
    }
    remember(world);
    let mut moment = Moment::here(world);
    let worked = world.trail.worked.get_value();
    moment.view = match worked.filter(|(key, _)| at.thing == Some(*key)) {
        Some((_, view)) => view,
        None => world.seen_at(at),
    };
    if !world.trail.is(Why::Around) {
        world.trail.keep(Why::Around, moment);
    }
    world.at.set(At {
        place: at.place,
        thing: None,
    });
    to_card(world, at.place);
}

/// A hand has come near again. In the same place, the caret goes on where it was.
pub fn came_near(world: World) {
    let Some(place) = world.far.held(world).or_else(|| world.nearest_place()) else {
        return;
    };
    if world.asking.is_open() {
        world.draw_place(place);
        world.come(place);
        world.at.set(At {
            place: Some(place.key),
            thing: None,
        });
        return;
    }
    let was = world.trail.steps.try_update_value(|steps| {
        steps.pop_if(|step| step.why == Why::Around && step.moment.at.place == Some(place.key))
    });
    match was.flatten() {
        Some(step) => {
            world.come(place);
            step.moment.restore_focus(world);
        }
        None => {
            world.trail.moved_on();
            world.draw_place(place);
            world.come(place);
            world.at.set(At {
                place: Some(place.key),
                thing: None,
            });
            to_place(world, place);
        }
    }
}

/// Something that had the focus, with everything about it that a person would miss.
#[derive(Clone)]
pub struct Field {
    element: HtmlElement,
    /// Finds it again when its contents were drawn anew.
    name: Option<String>,
    caret: Caret,
    scrolled: Vec<(Element, i32, i32)>,
    /// How wide the thing around it was.
    across: Option<f64>,
}

#[derive(Clone)]
enum Caret {
    None,
    /// In an input or a text area.
    Line {
        start: u32,
        end: u32,
        direction: String,
    },
    /// In any other text: from where it was drawn to where it ended.
    Text {
        from: (Node, u32),
        to: (Node, u32),
    },
}

impl Field {
    pub fn here(world: World) -> Option<Self> {
        let element = document()
            .active_element()?
            .dyn_into::<HtmlElement>()
            .ok()?;
        element.closest(".w-world").ok().flatten()?;
        Some(Self::of(world, element))
    }

    fn of(world: World, element: HtmlElement) -> Self {
        let caret = line_caret(&element)
            .or_else(text_caret)
            .unwrap_or(Caret::None);
        let mut scrolled = Vec::new();
        let mut next: Option<Element> = Some(element.clone().into());
        while let Some(at) = next {
            if at.class_list().contains("w-world") {
                break;
            }
            if at.scroll_height() > at.client_height() || at.scroll_width() > at.client_width() {
                scrolled.push((at.clone(), at.scroll_left(), at.scroll_top()));
            }
            next = at.parent_element();
        }
        Self {
            name: element.get_attribute("data-field"),
            across: across(world, &element),
            element,
            caret,
            scrolled,
        }
    }

    fn restore(&self, world: World, thing: Option<Key>) -> bool {
        let element = if self.element.is_connected() {
            Some(self.element.clone())
        } else {
            self.again(thing)
        };
        let Some(element) = element else {
            return false;
        };
        if !focus(&element) {
            return false;
        }
        match &self.caret {
            Caret::None => {}
            Caret::Line {
                start,
                end,
                direction,
            } => put_line_caret(&element, *start, *end, direction),
            Caret::Text { from, to } => {
                if let Ok(Some(selection)) = window().get_selection()
                    && from.0.is_connected()
                    && to.0.is_connected()
                {
                    let _ = selection.set_base_and_extent(&from.0, from.1, &to.0, to.1);
                }
            }
        }
        // A selection in a text that can be changed takes the focus with it.
        if document().active_element().as_deref() != Some(&element) {
            focus(&element);
        }
        // In a thing of another width the same height is another line, and it has kept its
        // own line in sight meanwhile.
        if across(world, &element) == self.across {
            for (element, left, top) in &self.scrolled {
                element.set_scroll_left(*left);
                element.set_scroll_top(*top);
            }
        }
        true
    }

    fn again(&self, thing: Option<Key>) -> Option<HtmlElement> {
        named(thing?, self.name.as_ref()?)
    }
}

/// How wide the thing around an element is.
fn across(world: World, element: &Element) -> Option<f64> {
    let thing = world.thing(at_of(element, world).thing?)?;
    Some(thing.slot.get_untracked().rect.w)
}

/// What the contents of a thing call `data-field="name"`.
fn named(thing: Key, name: &str) -> Option<HtmlElement> {
    let fields = element("thing", thing)?
        .query_selector_all("[data-field]")
        .ok()?;
    (0..fields.length())
        .filter_map(|at| fields.item(at)?.dyn_into::<HtmlElement>().ok())
        .find(|field| field.get_attribute("data-field").as_deref() == Some(name))
}

fn line_caret(element: &HtmlElement) -> Option<Caret> {
    let (start, end, direction) = if let Some(area) = element.dyn_ref::<HtmlTextAreaElement>() {
        (
            area.selection_start().ok()??,
            area.selection_end().ok()??,
            area.selection_direction().ok()?,
        )
    } else {
        let line = element.dyn_ref::<HtmlInputElement>()?;
        (
            line.selection_start().ok()??,
            line.selection_end().ok()??,
            line.selection_direction().ok()?,
        )
    };
    Some(Caret::Line {
        start,
        end,
        direction: direction.unwrap_or_else(|| "none".into()),
    })
}

fn put_line_caret(element: &HtmlElement, start: u32, end: u32, direction: &str) {
    if let Some(area) = element.dyn_ref::<HtmlTextAreaElement>() {
        let _ = area.set_selection_range_with_direction(start, end, direction);
    } else if let Some(line) = element.dyn_ref::<HtmlInputElement>() {
        let _ = line.set_selection_range_with_direction(start, end, direction);
    }
}

fn text_caret() -> Option<Caret> {
    let selection = window().get_selection().ok()??;
    let (from, to) = (selection.anchor_node()?, selection.focus_node()?);
    let inside = |node: &Node| {
        node.parent_element()
            .and_then(|parent| parent.closest(".w-world").ok().flatten())
            .is_some()
    };
    (inside(&from) && inside(&to)).then(|| Caret::Text {
        from: (from, selection.anchor_offset()),
        to: (to, selection.focus_offset()),
    })
}

fn element(kind: &str, key: Key) -> Option<HtmlElement> {
    document()
        .get_element_by_id(&format!("{kind}-{key}"))?
        .dyn_into()
        .ok()
}

/// Without letting the browser scroll. The view alone decides what is in sight.
fn focus(element: &HtmlElement) -> bool {
    let options = FocusOptions::new();
    options.set_prevent_scroll(true);
    let _ = element.focus_with_options(&options);
    document().active_element().as_deref() == Some(element)
}

fn stand_at(world: World, at: At) -> bool {
    match (at.thing, at.place) {
        (Some(key), _) => element("thing", key).is_some_and(|thing| focus(&thing)),
        (None, Some(key)) if world.inside.get_untracked() => {
            element("place", key).is_some_and(|place| focus(&place))
        }
        (None, place) => at_card(place),
    }
}

/// At the short form of a place. The card itself is a frame, and its name is what can be
/// pressed.
fn at_card(place: Option<Key>) -> bool {
    if let Some(key) = place {
        return element("card", key)
            .and_then(|card| first(&card, "button"))
            .is_some_and(|name| focus(&name));
    }
    // Nobody is anywhere, so keys belong to the world itself.
    if let Some(active) = document()
        .active_element()
        .and_then(|active| active.dyn_into::<HtmlElement>().ok())
    {
        let _ = active.blur();
    }
    true
}

fn first(element: &Element, selector: &str) -> Option<HtmlElement> {
    element
        .query_selector(selector)
        .ok()
        .flatten()?
        .dyn_into()
        .ok()
}

/// Something in a thing has lost the focus, in whatever way.
pub fn was_in(world: World, element: HtmlElement) {
    let thing = at_of(&element, world).thing;
    if let Some(thing) = thing.and_then(|key| world.thing(key))
        && element.closest(".w-body").ok().flatten().is_some()
    {
        thing.last.set_value(Some(Field::of(world, element)));
    }
}

/// Whoever reached for the lines around the world goes on where they were. What they
/// pressed there may be gone in a moment.
pub fn go_on(world: World) {
    if let Some(field) = world.trail.left.get_value() {
        let thing = world.at.get_untracked().thing;
        world.trail.focus_soon(move || field.restore(world, thing));
    }
}

/// A click on the frame of a thing chooses it. A caret that is already in it stays.
pub fn clicked(thing: Thing) {
    let Some(frame) = element("thing", thing.key) else {
        return;
    };
    let active = document().active_element();
    if !active.is_some_and(|active| frame.contains(Some(&active))) {
        focus(&frame);
    }
}

/// Keeps the caret of the thing someone is about to leave.
pub fn remember(world: World) {
    let At { place, thing } = world.at.get_untracked();
    let Some(thing) = thing.and_then(|key| world.thing(key)) else {
        return;
    };
    let inside = document().active_element().is_some_and(|active| {
        element("thing", thing.key).is_some_and(|own| own.contains(Some(&active)))
    });
    if inside {
        thing.last.set_value(Field::here(world));
    }
    if let Some(place) = place
        .and_then(|key| world.place(key))
        .filter(|_| !thing.loose)
    {
        place.last.set_value(Some(thing.key));
    }
}

/// The place whose short form has the focus.
pub fn on_card(world: World) -> Option<Key> {
    at_of(&document().active_element()?, world).place
}

pub fn to_card(world: World, place: Option<Key>) {
    world.trail.focus_soon(move || at_card(place));
}

/// To the first answer of something a place needs.
pub fn to_offer(world: World, place: Place, need: String) {
    world.trail.focus_soon(move || {
        let Some(needs) =
            element("place", place.key).and_then(|place| place.query_selector_all(".w-need").ok())
        else {
            return false;
        };
        (0..needs.length())
            .filter_map(|at| needs.item(at)?.dyn_into::<Element>().ok())
            .find(|shown| shown.get_attribute("data-id").as_ref() == Some(&need))
            .and_then(|shown| first(&shown, ".w-offer"))
            .is_some_and(|offer| focus(&offer))
    });
}

pub fn to_place(world: World, place: Place) {
    world
        .trail
        .focus_soon(move || element("place", place.key).is_some_and(|place| focus(&place)));
}

pub fn to_thing(world: World, thing: Thing) {
    world
        .trail
        .focus_soon(move || element("thing", thing.key).is_some_and(|thing| focus(&thing)));
}

/// To one field in a thing, by its `data-field`. It may still have to be drawn.
pub fn to_field(world: World, thing: Thing, name: String) {
    world
        .trail
        .focus_soon(move || named(thing.key, &name).is_some_and(|field| focus(&field)));
}

/// To a part of a thing, by its `data-field`: the first thing to press in it, or else the
/// part itself. It may still have to be drawn.
pub fn to_part(world: World, thing: Thing, name: &'static str) {
    world.trail.focus_soon(move || {
        named(thing.key, name)
            .is_some_and(|part| focus(&first(&part, "button, a[href]").unwrap_or(part)))
    });
}

/// Into the contents: to the last caret, or else to where writing starts.
pub fn into(world: World, thing: Thing) {
    world.trail.focus_soon(move || {
        if let Some(true) = thing.last.with_value(|last| {
            last.as_ref()
                .map(|field| field.restore(world, Some(thing.key)))
        }) {
            return true;
        }
        let Some(frame) = element("thing", thing.key) else {
            return false;
        };
        let field = [
            "[data-first]",
            ".w-body textarea, .w-body input, .w-body [contenteditable='true']",
        ]
        .into_iter()
        .find_map(|fields| first(&frame, fields));
        match field {
            Some(field) => focus(&field),
            // Contents that aren't there yet may still bring a field.
            None if !filled(&frame) => {
                focus(&frame);
                false
            }
            None => focus(&frame),
        }
    });
}

fn filled(frame: &HtmlElement) -> bool {
    frame.query_selector(".w-body > *").ok().flatten().is_some()
}

/// Where in the world an element is, by the frames around it.
pub fn at_of(element: &Element, world: World) -> At {
    let key = |kind: &str| {
        let frame = element
            .closest(&format!("[id^='{kind}-']"))
            .ok()
            .flatten()?;
        frame
            .id()
            .strip_prefix(kind)?
            .strip_prefix('-')?
            .parse()
            .ok()
    };
    let thing = key("thing");
    let place = key("place").or_else(|| key("card"));
    At {
        place: place.or_else(|| thing.and_then(|key| world.thing(key))?.place),
        thing,
    }
}
