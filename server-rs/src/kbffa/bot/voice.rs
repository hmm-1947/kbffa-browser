use super::BOT_NAMES;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Topic {
    Hello,
    Compliment,
    GoodGame,
    Thanks,
    Goodbye,
    Identity,
    Arena,
    Feather,
    Blocks,
    Bow,
    Pearl,
    Plate,
    Truce,
}

pub(super) fn chat_topic(message: &str) -> Option<(Topic, Option<usize>)> {
    let text = message.trim().to_ascii_lowercase();
    let words: Vec<_> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    let mentions = |terms: &[&str]| terms.iter().any(|term| words.contains(term));
    let greeting = ["hi", "hello", "hey", "yo"].contains(words.first()?);
    let name_at = if greeting { 1 } else { 0 };
    let addressed = BOT_NAMES.iter().position(|name| {
        words
            .get(name_at)
            .is_some_and(|word| word.eq_ignore_ascii_case(name))
    });
    let asks_for_help = mentions(&["how", "help", "tips", "tutorial"])
        || ["what does", "what is", "where do", "can i"]
            .iter()
            .any(|phrase| text.contains(phrase))
        || (addressed.is_some() && text.contains('?'));
    let topic = if asks_for_help {
        if mentions(&["plate", "plates"]) {
            Some(Topic::Plate)
        } else if mentions(&["pearl", "pearls"]) {
            Some(Topic::Pearl)
        } else if mentions(&["bow", "arrow", "arrows"]) {
            Some(Topic::Bow)
        } else if mentions(&["feather", "speed", "boost"]) {
            Some(Topic::Feather)
        } else if mentions(&["clutch", "block", "blocks", "bridge", "bridging"]) {
            Some(Topic::Blocks)
        } else if mentions(&["sneak", "crouch", "truce"]) {
            Some(Topic::Truce)
        } else if text.contains("who are you") || mentions(&["cps", "difficulty", "bots"]) {
            Some(Topic::Identity)
        } else if mentions(&["arena", "play", "knockback", "win"]) {
            Some(Topic::Arena)
        } else {
            None
        }
    } else {
        None
    };
    if let Some(topic) = topic {
        return Some((topic, addressed));
    }
    addressed?;
    let topic = if greeting {
        Topic::Hello
    } else if mentions(&["gg", "wp"]) || text.contains("good game") {
        Topic::GoodGame
    } else if mentions(&["thanks", "thank", "ty"]) {
        Topic::Thanks
    } else if mentions(&["bye", "goodbye"]) {
        Topic::Goodbye
    } else if mentions(&[
        "crazy", "insane", "cracked", "goated", "legend", "awesome", "amazing", "nice",
    ]) {
        Topic::Compliment
    } else {
        return None;
    };
    Some((topic, addressed))
}

pub(super) fn specialist(topic: Topic) -> usize {
    match topic {
        Topic::Feather => 1,
        Topic::Blocks => 2,
        Topic::Bow => 3,
        Topic::Pearl => 4,
        Topic::Plate => 5,
        _ => 0,
    }
}

pub(super) fn tips(topic: Topic) -> Option<&'static [&'static str]> {
    Some(match topic {
        Topic::Arena => &[
            "push people off the islands with the stick. try to keep solid ground behind you.",
            "own the middle of the island. an opponent at the edge has fewer ways to dodge.",
            "you win by sending people into the void. sprint into a stick hit for extra knockback.",
        ],
        Topic::Feather => &[
            "right-click the feather for a fifteen-second speed boost.",
            "tap use with the feather out, then switch back to your stick when you catch up.",
            "use the feather before you cross open ground. extra speed near an edge cuts both ways.",
        ],
        Topic::Blocks => &[
            "crouch at the edge and place a block against the side of the ledge to bridge.",
            "for a block clutch, aim at a nearby solid face and place something where your feet will land.",
            "if there's a gap, build from the edge while crouching. check the landing before you sprint.",
        ],
        Topic::Bow => &[
            "hold use to draw, then release. aim ahead of a moving target.",
            "charge the bow before releasing. a shot aimed at someone's landing spot is easier than a midair shot.",
            "wait for a clear lane, draw the bow, and lead the shot if they're moving across your view.",
        ],
        Topic::Pearl => &[
            "throw a pearl at reachable terrain. you'll teleport where it hits.",
            "if you're falling, throw early and aim for a platform with room to land.",
            "a pearl can get you to a higher island. aim for the floor rather than the underside.",
        ],
        Topic::Plate => &[
            "put a pressure plate on solid ground and step on it to launch yourself",
            "set a launch plate on a solid block, then walk onto it. steer toward where you want to land.",
            "place your plate under open air so you have room to launch. then step onto it.",
        ],
        Topic::Truce => &[
            "crouch to signal a truce. swinging again ends it.",
            "if you sneak, the bots give you a break until you attack again.",
            "crouching calls a timeout with the bots. hit someone when you're ready to fight again.",
        ],
        _ => return None,
    })
}

pub(super) struct Voice {
    pub hello: [&'static str; 3],
    pub friendly: [&'static str; 3],
    pub gg: [&'static str; 3],
    pub farewell: [&'static str; 3],
    pub identity: [&'static str; 3],
    pub missed_jump: [&'static str; 3],
    pub truce: [&'static str; 3],
    pub rivalry: [&'static str; 3],
    pub boast: [&'static str; 3],
}

impl Voice {
    pub fn reply(&self, topic: Topic) -> &[&'static str] {
        if let Some(lines) = tips(topic) {
            return lines;
        }
        match topic {
            Topic::Hello => &self.hello,
            Topic::Compliment | Topic::Thanks => &self.friendly,
            Topic::GoodGame => &self.gg,
            Topic::Goodbye => &self.farewell,
            _ => &self.identity,
        }
    }
}

pub(super) const VOICES: [Voice; BOT_NAMES.len()] = [
    Voice {
        hello: [
            "yo bro",
            "hey, you warmed up yet?",
            "sup, see you on the islands",
        ],
        friendly: [
            "i appreciate that bro",
            "cheers, that was close",
            "you got it bro",
        ],
        gg: [
            "gg bro, run it back?",
            "gg, that got messy",
            "well played. you almost had me",
        ],
        farewell: ["later bro", "catch you next round", "see you around"],
        identity: [
            "i'm jason. stick first, questions later.",
            "jason here. looking for a fair scrap.",
            "name's jason. i'm usually somewhere near the middle.",
        ],
        missed_jump: [
            "i swear that jump looked shorter from up there.",
            "nah bro, the island moved.",
            "nobody saw that. run it back.",
        ],
        truce: ["we good bro", "taking a breather?", "all good, i'll wait"],
        rivalry: [
            "nah bro, {name} gets {streak} and suddenly owns the island? run that back.",
            "i let {name} have one free hit and now it's {streak}. my bad bro.",
            "{name}, put that {streak}-streak down. i'm coming over.",
        ],
        boast: [
            "{streak} straight, bro. who's next?",
            "wait, was that {streak}? i lost count.",
            "someone cut me off before {streak} turns into a whole thing.",
        ],
    },
    Voice {
        hello: [
            "Hey! Race you to the middle.",
            "Hi! I was looking for a duel.",
            "You're just in time. Ready?",
        ],
        friendly: [
            "Thanks! That was fun.",
            "I'll take that as a win!",
            "Anytime. Keep moving!",
        ],
        gg: [
            "GG! Another run?",
            "That was close. Nice footwork!",
            "Well played! I need a rematch.",
        ],
        farewell: [
            "Later! Don't get slow on me.",
            "Catch you next time!",
            "See you at the starting line.",
        ],
        identity: [
            "I'm Maya. Give me a feather and a lane to run in.",
            "Maya. Catch me if you can!",
            "Name's Maya. I like short duels and long sprint lanes.",
        ],
        missed_jump: [
            "Too much feather. Not enough island.",
            "Okay! That was the warm-up jump.",
            "I beat everyone there. There was nothing there.",
        ],
        truce: [
            "Breather? Sure.",
            "Okay, pausing!",
            "I'll slow down for a second.",
        ],
        rivalry: [
            "Leave some kills for the rest of us, {name}! You've already got {streak}.",
            "{streak} is the number to beat. Don't slow down now, {name}!",
            "Rematch, {name}. I'm bringing the feather this time.",
        ],
        boast: [
            "{streak}! Try to keep up!",
            "That was {streak} and I'm just getting warmed up!",
            "Who wants the next race? I've got a {streak}-kill head start.",
        ],
    },
    Voice {
        hello: [
            "Hello. Mind the gap.",
            "Evening. Watch that loose footing.",
            "Hi. There's room on this bridge.",
        ],
        friendly: ["Much appreciated.", "Glad that held up.", "Happy to help."],
        gg: [
            "Good round. That bridge did its job.",
            "Well played. Solid footing won that one.",
            "Good game. Time to rebuild.",
        ],
        farewell: [
            "Take care on the way out.",
            "See you next build.",
            "Goodbye. Leave the bridge standing.",
        ],
        identity: [
            "I'm Theo. I'll build the route if there isn't one.",
            "Theo. I keep a few blocks handy.",
            "I'm Theo. You'll usually find me making the crossing a little safer.",
        ],
        missed_jump: [
            "Should have built one more block.",
            "I see the structural problem now.",
            "Right. Next time, build the bridge first.",
        ],
        truce: [
            "Let's check our footing first.",
            "Agreed. Hold this corner.",
            "All right. No rush.",
        ],
        rivalry: [
            "{name} got through the same gap {streak} times. I'm closing it.",
            "Clearly that bridge is working better for {name} than it is for me.",
            "Right. {streak} for {name}. Time to build a different way in.",
        ],
        boast: [
            "{streak} in a row. The bridge was worth the trouble.",
            "Solid footing. That's {streak}.",
            "Still standing after {streak}. I'll take it.",
        ],
    },
    Voice {
        hello: [
            "Hi. Clear shot today.",
            "Hey. Stay out of the lane.",
            "Hello. I've got high ground.",
        ],
        friendly: ["Thanks. Good angle.", "Appreciated.", "Glad that landed."],
        gg: [
            "GG. Good dodges.",
            "Clean round.",
            "Well played. You read my shots.",
        ],
        farewell: [
            "See you.",
            "Until next round.",
            "I'm holding this angle. Later.",
        ],
        identity: [
            "I'm Nina. I'll take a clear shot over a crowded duel.",
            "Nina. Keep moving if you see me draw.",
            "I'm Nina. I prefer high ground and a clear lane.",
        ],
        missed_jump: [
            "Good angle. No floor.",
            "Misjudged the drop.",
            "Lost my footing. Resetting.",
        ],
        truce: [
            "Bow down.",
            "Taking my hands off the string.",
            "Clear. We can pause.",
        ],
        rivalry: [
            "{name}. {streak}. Next arrow is yours.",
            "I have a clear shot on {name} now.",
            "Taking the high ground. You've had enough room, {name}.",
        ],
        boast: [
            "{streak}. Same angle.",
            "That's {streak}. Lane's still open.",
            "Count is {streak}. Anyone else crossing?",
        ],
    },
    Voice {
        hello: [
            "hey. did i miss the safe entrance?",
            "hi, that was definitely a planned landing",
            "look up. actually, don't",
        ],
        friendly: [
            "thanks. i meant to do most of that",
            "cheers. the pearl did the hard part",
            "anytime, assuming i land",
        ],
        gg: [
            "gg. counted two bad ideas and one good landing",
            "well played. i'm reclaiming that pearl",
            "gg, somehow that worked",
        ],
        farewell: [
            "catch you after the teleport",
            "later. taking the scenic route",
            "see you, assuming this pearl lands",
        ],
        identity: [
            "i'm eli. most of my shortcuts start with a pearl.",
            "eli here. i don't really use the stairs.",
            "i'm eli. if you lost me, try looking up.",
        ],
        missed_jump: [
            "apparently i should have taken the stairs.",
            "the shortcut went straight down.",
            "that's why i usually bring a pearl.",
        ],
        truce: [
            "sure. let me check where i landed",
            "all right, no more shortcuts",
            "pause accepted. floor confirmed",
        ],
        rivalry: [
            "{name} has {streak}. fine, i'm taking the shortcut.",
            "great. {name} has made this a pearl problem.",
            "keep looking at the bridge, {name}. that'll work out.",
        ],
        boast: [
            "{streak}. at least two landings were intentional.",
            "that's {streak}. don't ask where i came from.",
            "the shortcut works. {streak} times, apparently.",
        ],
    },
    Voice {
        hello: [
            "Hello! Step right up.",
            "Welcome. Keep an eye on the floor.",
            "Hey! The launch lane is open.",
        ],
        friendly: [
            "Thank you! I'll be here all round.",
            "Glad you enjoyed the ride.",
            "You're welcome. Watch your step!",
        ],
        gg: [
            "Well played! What a landing.",
            "GG! Same launch time tomorrow?",
            "Good game. You saw through my setup.",
        ],
        farewell: [
            "Safe travels!",
            "See you at the next launch.",
            "Bye! The exit is that way. Probably.",
        ],
        identity: [
            "I'm Ivy. My launch plates do most of the talking.",
            "Ivy here. Welcome to the launch lane!",
            "I'm Ivy. Mind your step around my plates.",
        ],
        missed_jump: [
            "That concludes today's safety demonstration.",
            "Please disregard that landing.",
            "The departure went fine. The rest needs work.",
        ],
        truce: [
            "Sure! The launch lane can wait.",
            "Deal. Ground floor for now.",
            "Hands off the plates, then.",
        ],
        rivalry: [
            "{streak} for {name}? The next launch is reserved in your name.",
            "Attention, {name}. Please report to the launch plate for your exit.",
            "No more easy landings for you, {name}. I'm moving the plate.",
        ],
        boast: [
            "{streak} departures and no return tickets!",
            "That's {streak} launches. Business is booming.",
            "{streak} on the board. Who's next in the departure lane?",
        ],
    },
];
