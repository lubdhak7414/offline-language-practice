//! The built-in practice corpus.
//!
//! Compiled into the binary rather than downloaded: the whole point of the
//! app is that it works with no network, and a first run with an empty
//! prompt list is indistinguishable from a broken install.
//!
//! Two kinds of prompt:
//!
//! - **Read-aloud** — `target_text` is set, so the recording can be compared
//!   word by word against a known reference and scored.
//! - **Open-ended** — `target_text` is `None`. There is no reference, so
//!   pronunciation is never scored; the feedback is grammar and fluency
//!   only. Inventing a pronunciation number for free speech would be a
//!   fabricated measurement, and the UI says so instead.
//!
//! Ids are deterministic (`builtin-{category}-{n}`) and seeding is
//! `INSERT OR IGNORE`, so adding prompts in a later release tops up an
//! existing database without touching anything a user has practised.

/// One compiled-in prompt.
pub struct BuiltinPrompt {
    pub id: &'static str,
    pub category: &'static str,
    pub topic: &'static str,
    /// What the screen shows: either framing for a read-aloud, or the
    /// question itself for an open-ended prompt.
    pub prompt_text: &'static str,
    /// The exact words to say, when there are any.
    pub target_text: Option<&'static str>,
    /// 1 beginner, 2 intermediate, 3 advanced.
    pub level: i64,
}

const fn read(
    id: &'static str,
    category: &'static str,
    topic: &'static str,
    prompt_text: &'static str,
    target_text: &'static str,
    level: i64,
) -> BuiltinPrompt {
    BuiltinPrompt {
        id,
        category,
        topic,
        prompt_text,
        target_text: Some(target_text),
        level,
    }
}

const fn open(
    id: &'static str,
    category: &'static str,
    topic: &'static str,
    prompt_text: &'static str,
    level: i64,
) -> BuiltinPrompt {
    BuiltinPrompt {
        id,
        category,
        topic,
        prompt_text,
        target_text: None,
        level,
    }
}

pub const CATEGORY_CONVERSATION: &str = "conversation";
pub const CATEGORY_INTERVIEW: &str = "interview";

pub const BUILTIN_PROMPTS: &[BuiltinPrompt] = &[
    // ─── Conversation: greetings and small talk ─────────────────────────
    read(
        "builtin-conversation-1",
        CATEGORY_CONVERSATION,
        "small talk",
        "Someone you have met once before says hello. Reply:",
        "Hi, good to see you again. How have you been?",
        1,
    ),
    read(
        "builtin-conversation-2",
        CATEGORY_CONVERSATION,
        "small talk",
        "A neighbor asks how your weekend was. Say:",
        "It was quiet, thanks. I finally caught up on sleep.",
        1,
    ),
    read(
        "builtin-conversation-3",
        CATEGORY_CONVERSATION,
        "small talk",
        "Make small talk about the weather:",
        "It has been raining all week, but I hear it clears up tomorrow.",
        1,
    ),
    read(
        "builtin-conversation-4",
        CATEGORY_CONVERSATION,
        "small talk",
        "You are leaving a conversation politely. Say:",
        "It was really nice talking to you. I should get going.",
        1,
    ),
    read(
        "builtin-conversation-5",
        CATEGORY_CONVERSATION,
        "small talk",
        "Introduce yourself to someone at a meetup:",
        "Hi, I do not think we have met. I am here with a friend.",
        1,
    ),
    open(
        "builtin-conversation-6",
        CATEGORY_CONVERSATION,
        "small talk",
        "Describe your typical morning, from waking up to leaving the house.",
        1,
    ),
    open(
        "builtin-conversation-7",
        CATEGORY_CONVERSATION,
        "small talk",
        "What did you do last weekend? Talk for about thirty seconds.",
        1,
    ),
    open(
        "builtin-conversation-8",
        CATEGORY_CONVERSATION,
        "small talk",
        "Tell me about the area you live in. What is good about it?",
        2,
    ),
    // ─── Conversation: ordering and eating out ──────────────────────────
    read(
        "builtin-conversation-9",
        CATEGORY_CONVERSATION,
        "ordering",
        "At a cafe, order a drink:",
        "Could I get a large coffee with milk, please?",
        1,
    ),
    read(
        "builtin-conversation-10",
        CATEGORY_CONVERSATION,
        "ordering",
        "Ask about something on the menu:",
        "Excuse me, does the soup have any dairy in it?",
        2,
    ),
    read(
        "builtin-conversation-11",
        CATEGORY_CONVERSATION,
        "ordering",
        "Order for two people:",
        "We will have the chicken and the pasta, and a jug of water.",
        2,
    ),
    read(
        "builtin-conversation-12",
        CATEGORY_CONVERSATION,
        "ordering",
        "Ask for the bill:",
        "Could we get the bill when you have a moment, please?",
        1,
    ),
    read(
        "builtin-conversation-13",
        CATEGORY_CONVERSATION,
        "ordering",
        "Send something back politely:",
        "Sorry to bother you, but I think this is the wrong order.",
        2,
    ),
    open(
        "builtin-conversation-14",
        CATEGORY_CONVERSATION,
        "ordering",
        "Describe your favorite meal and how it is made.",
        2,
    ),
    // ─── Conversation: shopping ─────────────────────────────────────────
    read(
        "builtin-conversation-15",
        CATEGORY_CONVERSATION,
        "shopping",
        "Ask a shop assistant for help:",
        "Excuse me, do you have this in a smaller size?",
        1,
    ),
    read(
        "builtin-conversation-16",
        CATEGORY_CONVERSATION,
        "shopping",
        "Return something:",
        "I would like to return this, please. I still have the receipt.",
        2,
    ),
    read(
        "builtin-conversation-17",
        CATEGORY_CONVERSATION,
        "shopping",
        "Ask about a price:",
        "Is this the sale price, or does the discount come off at the till?",
        2,
    ),
    read(
        "builtin-conversation-18",
        CATEGORY_CONVERSATION,
        "shopping",
        "Decline help politely:",
        "Thanks, I am just looking for now.",
        1,
    ),
    open(
        "builtin-conversation-19",
        CATEGORY_CONVERSATION,
        "shopping",
        "Describe something you bought recently and whether it was worth it.",
        2,
    ),
    // ─── Conversation: directions and travel ────────────────────────────
    read(
        "builtin-conversation-20",
        CATEGORY_CONVERSATION,
        "travel",
        "Ask for directions:",
        "Sorry, could you tell me how to get to the train station?",
        1,
    ),
    read(
        "builtin-conversation-21",
        CATEGORY_CONVERSATION,
        "travel",
        "Give directions:",
        "Go straight for two blocks, then turn left at the traffic lights.",
        1,
    ),
    read(
        "builtin-conversation-22",
        CATEGORY_CONVERSATION,
        "travel",
        "Check in at a hotel:",
        "Hello, I have a reservation under my last name for two nights.",
        2,
    ),
    read(
        "builtin-conversation-23",
        CATEGORY_CONVERSATION,
        "travel",
        "Ask about a delayed flight:",
        "Excuse me, has there been any update on the delay?",
        2,
    ),
    read(
        "builtin-conversation-24",
        CATEGORY_CONVERSATION,
        "travel",
        "Buy a ticket:",
        "One return ticket to the city center, please. When is the next one?",
        2,
    ),
    open(
        "builtin-conversation-25",
        CATEGORY_CONVERSATION,
        "travel",
        "Describe a trip you have taken. Where did you go and what happened?",
        2,
    ),
    open(
        "builtin-conversation-26",
        CATEGORY_CONVERSATION,
        "travel",
        "You have missed your connection. Explain the situation to a staff member.",
        3,
    ),
    // ─── Conversation: phone calls and appointments ─────────────────────
    read(
        "builtin-conversation-27",
        CATEGORY_CONVERSATION,
        "phone calls",
        "Answer a call from an unknown number:",
        "Hello, this is speaking. How can I help you?",
        1,
    ),
    read(
        "builtin-conversation-28",
        CATEGORY_CONVERSATION,
        "phone calls",
        "Book an appointment by phone:",
        "Hi, I would like to book an appointment for sometime next week.",
        2,
    ),
    read(
        "builtin-conversation-29",
        CATEGORY_CONVERSATION,
        "phone calls",
        "Ask someone to repeat themselves:",
        "Sorry, the line is not great. Could you say that again?",
        1,
    ),
    read(
        "builtin-conversation-30",
        CATEGORY_CONVERSATION,
        "phone calls",
        "Leave a voicemail:",
        "Hi, it is me calling about the delivery. Please give me a ring back.",
        2,
    ),
    read(
        "builtin-conversation-31",
        CATEGORY_CONVERSATION,
        "phone calls",
        "Reschedule:",
        "Something has come up, so I need to move our appointment if possible.",
        2,
    ),
    open(
        "builtin-conversation-32",
        CATEGORY_CONVERSATION,
        "phone calls",
        "Call a company to ask why your order has not arrived. Explain the problem.",
        3,
    ),
    // ─── Conversation: health ───────────────────────────────────────────
    read(
        "builtin-conversation-33",
        CATEGORY_CONVERSATION,
        "health",
        "Describe a symptom to a doctor:",
        "I have had a sore throat and a headache for about three days.",
        2,
    ),
    read(
        "builtin-conversation-34",
        CATEGORY_CONVERSATION,
        "health",
        "Ask about medication:",
        "How often should I take this, and should I take it with food?",
        2,
    ),
    read(
        "builtin-conversation-35",
        CATEGORY_CONVERSATION,
        "health",
        "Ask for a pharmacy recommendation:",
        "Is there anything you would recommend for a blocked nose?",
        2,
    ),
    open(
        "builtin-conversation-36",
        CATEGORY_CONVERSATION,
        "health",
        "Explain to a doctor how you injured yourself and what hurts now.",
        3,
    ),
    // ─── Conversation: at work ──────────────────────────────────────────
    read(
        "builtin-conversation-37",
        CATEGORY_CONVERSATION,
        "workplace",
        "Greet a colleague on Monday:",
        "Morning. Did you get a chance to look at that email I sent?",
        1,
    ),
    read(
        "builtin-conversation-38",
        CATEGORY_CONVERSATION,
        "workplace",
        "Ask for help:",
        "Do you have ten minutes at some point today? I am stuck on something.",
        2,
    ),
    read(
        "builtin-conversation-39",
        CATEGORY_CONVERSATION,
        "workplace",
        "Give a short status update:",
        "The first part is finished. The rest should be ready by Thursday.",
        2,
    ),
    read(
        "builtin-conversation-40",
        CATEGORY_CONVERSATION,
        "workplace",
        "Ask for time off:",
        "I wanted to check whether taking Friday off would cause any problems.",
        2,
    ),
    read(
        "builtin-conversation-41",
        CATEGORY_CONVERSATION,
        "workplace",
        "Chase something without sounding annoyed:",
        "Just circling back on this one. Is there anything you need from me?",
        3,
    ),
    open(
        "builtin-conversation-42",
        CATEGORY_CONVERSATION,
        "workplace",
        "Explain what you do at work to someone outside your field.",
        2,
    ),
    open(
        "builtin-conversation-43",
        CATEGORY_CONVERSATION,
        "workplace",
        "A deadline is going to slip. Tell your manager, and say what you propose.",
        3,
    ),
    // ─── Conversation: disagreeing and complaining ──────────────────────
    read(
        "builtin-conversation-44",
        CATEGORY_CONVERSATION,
        "disagreeing",
        "Disagree politely:",
        "I see what you mean, but I am not sure that would work for us.",
        2,
    ),
    read(
        "builtin-conversation-45",
        CATEGORY_CONVERSATION,
        "disagreeing",
        "Push back on a decision:",
        "Can I offer a different angle on that before we decide?",
        3,
    ),
    read(
        "builtin-conversation-46",
        CATEGORY_CONVERSATION,
        "disagreeing",
        "Complain about a service:",
        "I have been waiting over an hour, and nobody has been able to help.",
        2,
    ),
    read(
        "builtin-conversation-47",
        CATEGORY_CONVERSATION,
        "disagreeing",
        "Ask for something to be fixed:",
        "I would really appreciate it if this could be sorted out today.",
        2,
    ),
    read(
        "builtin-conversation-48",
        CATEGORY_CONVERSATION,
        "disagreeing",
        "Hold your position without escalating:",
        "I understand that is the policy, but it does not solve my problem.",
        3,
    ),
    open(
        "builtin-conversation-49",
        CATEGORY_CONVERSATION,
        "disagreeing",
        "A friend suggests a plan you do not want to join. Turn it down kindly.",
        2,
    ),
    open(
        "builtin-conversation-50",
        CATEGORY_CONVERSATION,
        "disagreeing",
        "Describe a time you disagreed with someone and how it was resolved.",
        3,
    ),
    // ─── Conversation: apologies and plans ──────────────────────────────
    read(
        "builtin-conversation-51",
        CATEGORY_CONVERSATION,
        "apologizing",
        "Apologize for being late:",
        "I am so sorry I am late. The traffic was much worse than I expected.",
        1,
    ),
    read(
        "builtin-conversation-52",
        CATEGORY_CONVERSATION,
        "apologizing",
        "Apologize for a mistake at work:",
        "That was my mistake, and I have already started fixing it.",
        2,
    ),
    read(
        "builtin-conversation-53",
        CATEGORY_CONVERSATION,
        "making plans",
        "Invite someone out:",
        "Are you free on Saturday? A few of us are going for dinner.",
        1,
    ),
    read(
        "builtin-conversation-54",
        CATEGORY_CONVERSATION,
        "making plans",
        "Suggest a different time:",
        "Saturday is tricky for me. Would Sunday afternoon work instead?",
        2,
    ),
    read(
        "builtin-conversation-55",
        CATEGORY_CONVERSATION,
        "making plans",
        "Confirm arrangements:",
        "So that is seven this evening at the place near the station. See you there.",
        2,
    ),
    read(
        "builtin-conversation-56",
        CATEGORY_CONVERSATION,
        "making plans",
        "Cancel at short notice:",
        "I am really sorry, but I am not going to make it tonight.",
        2,
    ),
    open(
        "builtin-conversation-57",
        CATEGORY_CONVERSATION,
        "making plans",
        "Plan a day out for a visiting friend. Say where you would take them and why.",
        2,
    ),
    open(
        "builtin-conversation-58",
        CATEGORY_CONVERSATION,
        "small talk",
        "Tell a short story about something that happened to you recently.",
        3,
    ),
    open(
        "builtin-conversation-59",
        CATEGORY_CONVERSATION,
        "small talk",
        "Explain a hobby of yours to someone who has never tried it.",
        2,
    ),
    open(
        "builtin-conversation-60",
        CATEGORY_CONVERSATION,
        "small talk",
        "Describe someone you admire and what you have learned from them.",
        3,
    ),
    // ─── Conversation: greetings and small talk (more) ──────────────────
    read(
        "builtin-conversation-61",
        CATEGORY_CONVERSATION,
        "small talk",
        "Greet a colleague in the hallway:",
        "Hey, how is your day going so far?",
        1,
    ),
    read(
        "builtin-conversation-62",
        CATEGORY_CONVERSATION,
        "small talk",
        "Ask someone about their job:",
        "What do you do for work? Do you enjoy it?",
        1,
    ),
    read(
        "builtin-conversation-63",
        CATEGORY_CONVERSATION,
        "small talk",
        "Compliment a friend:",
        "I like your jacket. Where did you get it?",
        1,
    ),
    read(
        "builtin-conversation-64",
        CATEGORY_CONVERSATION,
        "small talk",
        "Ask a friend about their trip:",
        "You look relaxed. Did you have a good time on your trip?",
        2,
    ),
    read(
        "builtin-conversation-65",
        CATEGORY_CONVERSATION,
        "small talk",
        "Keep the conversation going:",
        "That sounds interesting. What made you decide to try it?",
        2,
    ),
    open(
        "builtin-conversation-66",
        CATEGORY_CONVERSATION,
        "small talk",
        "Introduce yourself to a new neighbor. Say where you are from and what you do.",
        1,
    ),
    open(
        "builtin-conversation-67",
        CATEGORY_CONVERSATION,
        "small talk",
        "Talk about your favorite season and what you like to do during it.",
        2,
    ),
    open(
        "builtin-conversation-68",
        CATEGORY_CONVERSATION,
        "small talk",
        "Describe your best friend and how you met.",
        2,
    ),
    // ─── Conversation: more ordering and eating out ─────────────────────
    read(
        "builtin-conversation-69",
        CATEGORY_CONVERSATION,
        "ordering",
        "Ask for a table:",
        "Hello, do you have a table for four?",
        1,
    ),
    read(
        "builtin-conversation-70",
        CATEGORY_CONVERSATION,
        "ordering",
        "Ask for a recommendation:",
        "What would you recommend? I am not sure what to choose.",
        2,
    ),
    read(
        "builtin-conversation-71",
        CATEGORY_CONVERSATION,
        "ordering",
        "Mention a food allergy:",
        "I am allergic to peanuts, so please make sure there are none in this.",
        2,
    ),
    read(
        "builtin-conversation-72",
        CATEGORY_CONVERSATION,
        "ordering",
        "Ask for a change to a dish:",
        "Could I have the salad without onions and with the dressing on the side?",
        2,
    ),
    read(
        "builtin-conversation-73",
        CATEGORY_CONVERSATION,
        "ordering",
        "Ask to pay separately:",
        "Excuse me, could we pay separately, please?",
        1,
    ),
    open(
        "builtin-conversation-74",
        CATEGORY_CONVERSATION,
        "ordering",
        "You are ordering takeout by phone for your family. Say what you want and ask how long it will take.",
        2,
    ),
    // ─── Conversation: more shopping ────────────────────────────────────
    read(
        "builtin-conversation-75",
        CATEGORY_CONVERSATION,
        "shopping",
        "Ask where something is:",
        "Where can I find the milk and eggs?",
        1,
    ),
    read(
        "builtin-conversation-76",
        CATEGORY_CONVERSATION,
        "shopping",
        "Ask about payment:",
        "Do you take cards, or is it cash only?",
        2,
    ),
    read(
        "builtin-conversation-77",
        CATEGORY_CONVERSATION,
        "shopping",
        "Ask about a warranty:",
        "Before I decide, could you tell me how long the warranty lasts and what it covers?",
        3,
    ),
    read(
        "builtin-conversation-78",
        CATEGORY_CONVERSATION,
        "shopping",
        "Ask to try something on:",
        "May I try this on? Where are the fitting rooms?",
        2,
    ),
    open(
        "builtin-conversation-79",
        CATEGORY_CONVERSATION,
        "shopping",
        "Tell a friend whether you think an expensive item is worth buying, and give your reasons.",
        3,
    ),
    // ─── Conversation: more directions and travel ───────────────────────
    read(
        "builtin-conversation-80",
        CATEGORY_CONVERSATION,
        "travel",
        "Ask about a platform:",
        "Which platform does the train to the airport leave from?",
        2,
    ),
    read(
        "builtin-conversation-81",
        CATEGORY_CONVERSATION,
        "travel",
        "Ask the bus driver:",
        "Does this bus stop near the museum?",
        1,
    ),
    read(
        "builtin-conversation-82",
        CATEGORY_CONVERSATION,
        "travel",
        "Ask a taxi driver:",
        "Could you take me to the airport, please? How long will it take?",
        2,
    ),
    read(
        "builtin-conversation-83",
        CATEGORY_CONVERSATION,
        "travel",
        "Ask for help with a bag:",
        "Excuse me, could you help me lift this bag?",
        1,
    ),
    read(
        "builtin-conversation-84",
        CATEGORY_CONVERSATION,
        "travel",
        "Report a lost item:",
        "I think I left my bag on the train an hour ago. Who should I speak to?",
        3,
    ),
    open(
        "builtin-conversation-85",
        CATEGORY_CONVERSATION,
        "travel",
        "Describe the way you usually travel to work or school, and what you think of it.",
        2,
    ),
    open(
        "builtin-conversation-86",
        CATEGORY_CONVERSATION,
        "travel",
        "Plan a trip with a friend on a small budget. Say where you would go and how you would save money.",
        3,
    ),
    // ─── Conversation: more phone calls ─────────────────────────────────
    read(
        "builtin-conversation-87",
        CATEGORY_CONVERSATION,
        "phone calls",
        "Ask to speak to someone:",
        "Could I speak to the person who handles billing, please?",
        2,
    ),
    read(
        "builtin-conversation-88",
        CATEGORY_CONVERSATION,
        "phone calls",
        "Take a message:",
        "She is not here right now. Can I take a message?",
        1,
    ),
    read(
        "builtin-conversation-89",
        CATEGORY_CONVERSATION,
        "phone calls",
        "End a call politely:",
        "Thank you for your help. I will call back if I have any other questions.",
        2,
    ),
    read(
        "builtin-conversation-90",
        CATEGORY_CONVERSATION,
        "phone calls",
        "Say you will call back:",
        "Sorry, I am busy. Can I call you back later?",
        1,
    ),
    open(
        "builtin-conversation-91",
        CATEGORY_CONVERSATION,
        "phone calls",
        "Leave a voicemail for a friend to invite them to dinner. Give the day, the time, and what you plan to cook.",
        2,
    ),
    // ─── Conversation: more health ──────────────────────────────────────
    read(
        "builtin-conversation-92",
        CATEGORY_CONVERSATION,
        "health",
        "Check in at the clinic:",
        "Hello, I have an appointment with the doctor this morning.",
        1,
    ),
    read(
        "builtin-conversation-93",
        CATEGORY_CONVERSATION,
        "health",
        "Describe some pain:",
        "It hurts when I bend my knee, and it gets worse at night.",
        2,
    ),
    read(
        "builtin-conversation-94",
        CATEGORY_CONVERSATION,
        "health",
        "Ask about recovery:",
        "How long will it take to recover, and when can I go back to work?",
        3,
    ),
    open(
        "builtin-conversation-95",
        CATEGORY_CONVERSATION,
        "health",
        "Describe what you do to stay healthy, and one habit you would like to change.",
        2,
    ),
    // ─── Conversation: more at work ─────────────────────────────────────
    read(
        "builtin-conversation-96",
        CATEGORY_CONVERSATION,
        "workplace",
        "Say you are leaving for the day:",
        "I am heading out now. See you tomorrow.",
        1,
    ),
    read(
        "builtin-conversation-97",
        CATEGORY_CONVERSATION,
        "workplace",
        "Offer to help a colleague:",
        "Would you like me to take a look at that with you?",
        2,
    ),
    read(
        "builtin-conversation-98",
        CATEGORY_CONVERSATION,
        "workplace",
        "Ask about a meeting:",
        "What time is the meeting, and do I need to bring anything?",
        2,
    ),
    read(
        "builtin-conversation-99",
        CATEGORY_CONVERSATION,
        "workplace",
        "Ask for more time politely:",
        "Would it be possible to have until the end of the week to finish this properly?",
        3,
    ),
    read(
        "builtin-conversation-100",
        CATEGORY_CONVERSATION,
        "workplace",
        "Share good news with the team:",
        "I am happy to say the client approved the plan, so we can begin next week.",
        3,
    ),
    open(
        "builtin-conversation-101",
        CATEGORY_CONVERSATION,
        "workplace",
        "Describe your ideal workplace. What does the office look like, and how do people work together?",
        2,
    ),
    open(
        "builtin-conversation-102",
        CATEGORY_CONVERSATION,
        "workplace",
        "A colleague keeps interrupting you in meetings. Explain the problem to them calmly.",
        3,
    ),
    // ─── Conversation: home and neighbors ───────────────────────────────
    read(
        "builtin-conversation-103",
        CATEGORY_CONVERSATION,
        "housing",
        "Report a problem to your landlord:",
        "The heating is not working. Could someone come and look at it?",
        2,
    ),
    read(
        "builtin-conversation-104",
        CATEGORY_CONVERSATION,
        "housing",
        "Meet a new neighbor:",
        "Hi, I have just moved in next door. It is nice to meet you.",
        1,
    ),
    read(
        "builtin-conversation-105",
        CATEGORY_CONVERSATION,
        "housing",
        "Ask a neighbor to keep the noise down:",
        "Sorry to ask, but could you turn the music down a little after ten?",
        2,
    ),
    read(
        "builtin-conversation-106",
        CATEGORY_CONVERSATION,
        "housing",
        "Ask about renting an apartment:",
        "Is the rent for this apartment paid monthly, and are the bills included?",
        2,
    ),
    open(
        "builtin-conversation-107",
        CATEGORY_CONVERSATION,
        "housing",
        "Describe your home. Which room do you like best, and why?",
        2,
    ),
    open(
        "builtin-conversation-108",
        CATEGORY_CONVERSATION,
        "housing",
        "You are looking for a new place to live. Tell an agent what you need and what you can pay.",
        3,
    ),
    // ─── Conversation: banks and post offices ───────────────────────────
    read(
        "builtin-conversation-109",
        CATEGORY_CONVERSATION,
        "services",
        "Open an account at the bank:",
        "I would like to open a savings account. What do I need to bring?",
        2,
    ),
    read(
        "builtin-conversation-110",
        CATEGORY_CONVERSATION,
        "services",
        "Send a parcel abroad:",
        "I want to send this parcel abroad. How much will it cost?",
        2,
    ),
    read(
        "builtin-conversation-111",
        CATEGORY_CONVERSATION,
        "services",
        "Report a lost card:",
        "I lost my bank card this morning, and I would like to block it right away.",
        3,
    ),
    open(
        "builtin-conversation-112",
        CATEGORY_CONVERSATION,
        "services",
        "Call your bank about a charge you do not recognize. Explain what happened and what you want done.",
        3,
    ),
    // ─── Conversation: family and celebrations ──────────────────────────
    read(
        "builtin-conversation-113",
        CATEGORY_CONVERSATION,
        "family",
        "Talk about your family:",
        "I have two brothers and one sister. We are all very close.",
        1,
    ),
    read(
        "builtin-conversation-114",
        CATEGORY_CONVERSATION,
        "family",
        "Ask about someone's children:",
        "How old are your children now, and what do they enjoy doing?",
        2,
    ),
    read(
        "builtin-conversation-115",
        CATEGORY_CONVERSATION,
        "family",
        "Wish someone a happy birthday:",
        "Happy birthday. I hope you have a wonderful day.",
        1,
    ),
    open(
        "builtin-conversation-116",
        CATEGORY_CONVERSATION,
        "family",
        "Describe a family tradition or celebration that matters to you.",
        2,
    ),
    // ─── Conversation: hobbies and opinions ─────────────────────────────
    read(
        "builtin-conversation-117",
        CATEGORY_CONVERSATION,
        "hobbies",
        "Talk about a hobby:",
        "In my free time I like to cook and go for long walks.",
        1,
    ),
    read(
        "builtin-conversation-118",
        CATEGORY_CONVERSATION,
        "hobbies",
        "Recommend a film:",
        "You should watch it. The story is simple, but the ending really surprised me.",
        2,
    ),
    open(
        "builtin-conversation-119",
        CATEGORY_CONVERSATION,
        "hobbies",
        "Recommend a book, film, or show to a friend. Say what it is about without spoiling it.",
        3,
    ),
    open(
        "builtin-conversation-120",
        CATEGORY_CONVERSATION,
        "hobbies",
        "Describe the last time you learned a new skill and how it went.",
        2,
    ),
    // ─── Interview: opening and self-introduction ───────────────────────
    read(
        "builtin-interview-1",
        CATEGORY_INTERVIEW,
        "opening",
        "Greet the interviewer:",
        "Thanks for making the time today. It is good to meet you.",
        1,
    ),
    read(
        "builtin-interview-2",
        CATEGORY_INTERVIEW,
        "opening",
        "Open a one-line summary of yourself:",
        "I have spent the last four years working on customer facing products.",
        2,
    ),
    read(
        "builtin-interview-3",
        CATEGORY_INTERVIEW,
        "opening",
        "Bridge from your background to the role:",
        "That experience lines up closely with what this role seems to need.",
        2,
    ),
    open(
        "builtin-interview-4",
        CATEGORY_INTERVIEW,
        "opening",
        "Tell me about yourself. Keep it under ninety seconds.",
        1,
    ),
    open(
        "builtin-interview-5",
        CATEGORY_INTERVIEW,
        "opening",
        "Walk me through your resume, most recent role first.",
        2,
    ),
    open(
        "builtin-interview-6",
        CATEGORY_INTERVIEW,
        "opening",
        "Why are you looking for a new role right now?",
        2,
    ),
    open(
        "builtin-interview-7",
        CATEGORY_INTERVIEW,
        "opening",
        "What do you know about what we do here?",
        2,
    ),
    // ─── Interview: experience and behavioral ──────────────────────────
    read(
        "builtin-interview-8",
        CATEGORY_INTERVIEW,
        "behavioral",
        "Set up the situation in a STAR answer:",
        "Last year our team took over a project that was already behind schedule.",
        2,
    ),
    read(
        "builtin-interview-9",
        CATEGORY_INTERVIEW,
        "behavioral",
        "State your specific task:",
        "My job was to work out what was blocking us and get us back on track.",
        2,
    ),
    read(
        "builtin-interview-10",
        CATEGORY_INTERVIEW,
        "behavioral",
        "Describe the action you took:",
        "I mapped out every dependency and cut the two that were not essential.",
        3,
    ),
    read(
        "builtin-interview-11",
        CATEGORY_INTERVIEW,
        "behavioral",
        "Give the result with a number in it:",
        "We shipped three weeks later, and support tickets dropped by about half.",
        3,
    ),
    open(
        "builtin-interview-12",
        CATEGORY_INTERVIEW,
        "behavioral",
        "Tell me about a time you had to deliver under a tight deadline.",
        2,
    ),
    open(
        "builtin-interview-13",
        CATEGORY_INTERVIEW,
        "behavioral",
        "Describe a project you are proud of. What was your specific contribution?",
        2,
    ),
    open(
        "builtin-interview-14",
        CATEGORY_INTERVIEW,
        "behavioral",
        "Tell me about a time you had to learn something quickly.",
        2,
    ),
    open(
        "builtin-interview-15",
        CATEGORY_INTERVIEW,
        "behavioral",
        "Give an example of a decision you made with incomplete information.",
        3,
    ),
    open(
        "builtin-interview-16",
        CATEGORY_INTERVIEW,
        "behavioral",
        "Tell me about a time you changed your mind after hearing an argument.",
        3,
    ),
    // ─── Interview: teamwork and conflict ───────────────────────────────
    read(
        "builtin-interview-17",
        CATEGORY_INTERVIEW,
        "teamwork",
        "Describe how you work with others:",
        "I try to ask questions early rather than guess and rework things later.",
        2,
    ),
    read(
        "builtin-interview-18",
        CATEGORY_INTERVIEW,
        "teamwork",
        "Frame a disagreement without blaming anyone:",
        "We wanted the same outcome, but we disagreed about the order of the work.",
        3,
    ),
    open(
        "builtin-interview-19",
        CATEGORY_INTERVIEW,
        "teamwork",
        "Tell me about a conflict with a colleague and how you handled it.",
        2,
    ),
    open(
        "builtin-interview-20",
        CATEGORY_INTERVIEW,
        "teamwork",
        "Describe a time you had to give someone difficult feedback.",
        3,
    ),
    open(
        "builtin-interview-21",
        CATEGORY_INTERVIEW,
        "teamwork",
        "How do you work with people whose style is very different from yours?",
        2,
    ),
    open(
        "builtin-interview-22",
        CATEGORY_INTERVIEW,
        "teamwork",
        "Tell me about a time you helped someone else succeed.",
        2,
    ),
    // ─── Interview: failure and growth ──────────────────────────────────
    read(
        "builtin-interview-23",
        CATEGORY_INTERVIEW,
        "failure",
        "Own a mistake without over-apologizing:",
        "I misjudged how long the migration would take, and I said so early.",
        3,
    ),
    read(
        "builtin-interview-24",
        CATEGORY_INTERVIEW,
        "failure",
        "Say what changed afterwards:",
        "Since then I break estimates down before committing to a date.",
        2,
    ),
    open(
        "builtin-interview-25",
        CATEGORY_INTERVIEW,
        "failure",
        "Tell me about a time you failed. What did you take from it?",
        2,
    ),
    open(
        "builtin-interview-26",
        CATEGORY_INTERVIEW,
        "failure",
        "What is the hardest feedback you have received, and what did you do?",
        3,
    ),
    open(
        "builtin-interview-27",
        CATEGORY_INTERVIEW,
        "failure",
        "Describe something you are actively trying to get better at.",
        2,
    ),
    // ─── Interview: strengths, weaknesses, motivation ───────────────────
    read(
        "builtin-interview-28",
        CATEGORY_INTERVIEW,
        "strengths",
        "Claim a strength with evidence attached:",
        "I am good at untangling problems that nobody has written down yet.",
        3,
    ),
    read(
        "builtin-interview-29",
        CATEGORY_INTERVIEW,
        "strengths",
        "Give a real weakness and the guard rail you use:",
        "I go too deep on detail, so I set a time limit before I start.",
        3,
    ),
    open(
        "builtin-interview-30",
        CATEGORY_INTERVIEW,
        "strengths",
        "What would your last manager say you are best at?",
        2,
    ),
    open(
        "builtin-interview-31",
        CATEGORY_INTERVIEW,
        "strengths",
        "What is your biggest weakness? Be specific and honest.",
        2,
    ),
    open(
        "builtin-interview-32",
        CATEGORY_INTERVIEW,
        "motivation",
        "Why do you want this job in particular?",
        1,
    ),
    open(
        "builtin-interview-33",
        CATEGORY_INTERVIEW,
        "motivation",
        "What kind of work makes you lose track of time?",
        2,
    ),
    open(
        "builtin-interview-34",
        CATEGORY_INTERVIEW,
        "motivation",
        "Where would you like to be in three years?",
        2,
    ),
    // ─── Interview: explaining your work ────────────────────────────────
    read(
        "builtin-interview-35",
        CATEGORY_INTERVIEW,
        "explaining",
        "Start a technical explanation for a non-expert:",
        "The simplest way to think about it is a queue with one door.",
        3,
    ),
    read(
        "builtin-interview-36",
        CATEGORY_INTERVIEW,
        "explaining",
        "Check that you are being understood:",
        "Does that make sense so far, or should I go over that part again?",
        2,
    ),
    open(
        "builtin-interview-37",
        CATEGORY_INTERVIEW,
        "explaining",
        "Explain the most complicated thing you have built, to someone non-technical.",
        3,
    ),
    open(
        "builtin-interview-38",
        CATEGORY_INTERVIEW,
        "explaining",
        "Walk me through how you would approach a problem you have never seen before.",
        3,
    ),
    open(
        "builtin-interview-39",
        CATEGORY_INTERVIEW,
        "explaining",
        "Teach me something you know well, in one minute.",
        2,
    ),
    // ─── Interview: pressure and edge cases ─────────────────────────────
    read(
        "builtin-interview-40",
        CATEGORY_INTERVIEW,
        "pressure",
        "Buy yourself a moment without filler words:",
        "That is a good question. Let me think about it for a second.",
        1,
    ),
    read(
        "builtin-interview-41",
        CATEGORY_INTERVIEW,
        "pressure",
        "Admit you do not know something:",
        "I have not worked with that directly, but here is how I would start.",
        2,
    ),
    read(
        "builtin-interview-42",
        CATEGORY_INTERVIEW,
        "pressure",
        "Ask for clarification:",
        "Just so I answer the right question, do you mean the technical side?",
        2,
    ),
    open(
        "builtin-interview-43",
        CATEGORY_INTERVIEW,
        "pressure",
        "You are asked about a gap in your work history. Explain it.",
        3,
    ),
    open(
        "builtin-interview-44",
        CATEGORY_INTERVIEW,
        "pressure",
        "You are asked about a skill on the job description you do not have. Answer.",
        3,
    ),
    open(
        "builtin-interview-45",
        CATEGORY_INTERVIEW,
        "pressure",
        "Why did you leave your last role?",
        2,
    ),
    // ─── Interview: money ───────────────────────────────────────────────
    read(
        "builtin-interview-46",
        CATEGORY_INTERVIEW,
        "salary",
        "Defer the salary question early on:",
        "I would rather understand the role first, if that is alright.",
        2,
    ),
    read(
        "builtin-interview-47",
        CATEGORY_INTERVIEW,
        "salary",
        "State a range with a reason:",
        "Based on the market and my experience, I am looking in that range.",
        3,
    ),
    read(
        "builtin-interview-48",
        CATEGORY_INTERVIEW,
        "salary",
        "Negotiate without closing the door:",
        "I am excited about this. Is there any flexibility on the base?",
        3,
    ),
    read(
        "builtin-interview-49",
        CATEGORY_INTERVIEW,
        "salary",
        "Ask for time to consider an offer:",
        "Thank you. Could I have a couple of days to think it over?",
        2,
    ),
    open(
        "builtin-interview-50",
        CATEGORY_INTERVIEW,
        "salary",
        "You are asked your current salary. Answer without giving a number.",
        3,
    ),
    open(
        "builtin-interview-51",
        CATEGORY_INTERVIEW,
        "salary",
        "An offer comes in below your range. Respond out loud.",
        3,
    ),
    // ─── Interview: closing ─────────────────────────────────────────────
    read(
        "builtin-interview-52",
        CATEGORY_INTERVIEW,
        "closing",
        "Ask about the team:",
        "What does a typical week look like for someone in this role?",
        1,
    ),
    read(
        "builtin-interview-53",
        CATEGORY_INTERVIEW,
        "closing",
        "Ask about success:",
        "How would you know, six months in, that this hire went well?",
        2,
    ),
    read(
        "builtin-interview-54",
        CATEGORY_INTERVIEW,
        "closing",
        "Ask about the hard parts:",
        "What is the part of this job that people find most difficult?",
        2,
    ),
    read(
        "builtin-interview-55",
        CATEGORY_INTERVIEW,
        "closing",
        "Ask about next steps:",
        "What are the next steps, and when should I expect to hear back?",
        1,
    ),
    read(
        "builtin-interview-56",
        CATEGORY_INTERVIEW,
        "closing",
        "Close with interest:",
        "This sounds like the kind of work I want to be doing. Thank you.",
        2,
    ),
    open(
        "builtin-interview-57",
        CATEGORY_INTERVIEW,
        "closing",
        "What questions do you have for us?",
        1,
    ),
    open(
        "builtin-interview-58",
        CATEGORY_INTERVIEW,
        "closing",
        "Summarize, in thirty seconds, why you are a good fit for this role.",
        3,
    ),
    open(
        "builtin-interview-59",
        CATEGORY_INTERVIEW,
        "closing",
        "Is there anything we have not asked that you want us to know?",
        2,
    ),
    open(
        "builtin-interview-60",
        CATEGORY_INTERVIEW,
        "closing",
        "Leave a short voicemail following up after an interview.",
        2,
    ),
    // ─── Interview: more openings ───────────────────────────────────────
    read(
        "builtin-interview-61",
        CATEGORY_INTERVIEW,
        "opening",
        "Check in at reception:",
        "Hello, I am here for an interview at ten this morning.",
        1,
    ),
    read(
        "builtin-interview-62",
        CATEGORY_INTERVIEW,
        "opening",
        "Answer a question about your journey:",
        "Yes, I found it easily. I left early, just in case.",
        2,
    ),
    open(
        "builtin-interview-63",
        CATEGORY_INTERVIEW,
        "opening",
        "Tell me about your education and how it prepared you for this role.",
        2,
    ),
    open(
        "builtin-interview-64",
        CATEGORY_INTERVIEW,
        "opening",
        "What made you apply for this position, and what did you like about the company?",
        2,
    ),
    open(
        "builtin-interview-65",
        CATEGORY_INTERVIEW,
        "opening",
        "What are you good at? Give one example.",
        1,
    ),
    // ─── Interview: more experience and behavioral ─────────────────────
    read(
        "builtin-interview-66",
        CATEGORY_INTERVIEW,
        "behavioral",
        "Start an example about leadership:",
        "I was asked to lead a small group even though I was the newest member.",
        2,
    ),
    read(
        "builtin-interview-67",
        CATEGORY_INTERVIEW,
        "behavioral",
        "Explain your reasoning:",
        "I chose that option because it carried the least risk and still met the deadline.",
        3,
    ),
    read(
        "builtin-interview-68",
        CATEGORY_INTERVIEW,
        "behavioral",
        "Describe a quick response:",
        "When the system went down, I called the team together and shared a simple plan.",
        2,
    ),
    read(
        "builtin-interview-69",
        CATEGORY_INTERVIEW,
        "behavioral",
        "Explain how you measured success:",
        "We agreed on a clear goal at the start, so it was easy to tell when we had reached it.",
        3,
    ),
    open(
        "builtin-interview-70",
        CATEGORY_INTERVIEW,
        "behavioral",
        "Tell me about a time you went above and beyond for a customer.",
        2,
    ),
    open(
        "builtin-interview-71",
        CATEGORY_INTERVIEW,
        "behavioral",
        "Describe a time you managed several priorities at once. How did you decide what came first?",
        2,
    ),
    open(
        "builtin-interview-72",
        CATEGORY_INTERVIEW,
        "behavioral",
        "Tell me about a time you took the initiative without being asked.",
        3,
    ),
    open(
        "builtin-interview-73",
        CATEGORY_INTERVIEW,
        "behavioral",
        "Describe a situation where you had to persuade people who did not want to change.",
        3,
    ),
    open(
        "builtin-interview-74",
        CATEGORY_INTERVIEW,
        "behavioral",
        "Give an example of a goal you set for yourself and how you reached it.",
        2,
    ),
    // ─── Interview: more teamwork and leadership ────────────────────────
    read(
        "builtin-interview-75",
        CATEGORY_INTERVIEW,
        "teamwork",
        "Describe your role in a team:",
        "I am usually the one who keeps track of details and checks that nothing is missed.",
        2,
    ),
    read(
        "builtin-interview-76",
        CATEGORY_INTERVIEW,
        "teamwork",
        "Say you enjoy working with others:",
        "I enjoy working with others because we can share ideas.",
        1,
    ),
    read(
        "builtin-interview-77",
        CATEGORY_INTERVIEW,
        "teamwork",
        "Describe how you support a colleague:",
        "If a colleague is falling behind, I ask what is in the way before I offer to help.",
        3,
    ),
    open(
        "builtin-interview-78",
        CATEGORY_INTERVIEW,
        "teamwork",
        "Do you prefer working alone or in a team? Why?",
        2,
    ),
    open(
        "builtin-interview-79",
        CATEGORY_INTERVIEW,
        "teamwork",
        "How would you handle a team member who is not doing their share of the work?",
        3,
    ),
    open(
        "builtin-interview-80",
        CATEGORY_INTERVIEW,
        "teamwork",
        "Tell me about a time you had to lead a group without being the manager.",
        3,
    ),
    // ─── Interview: situational questions ───────────────────────────────
    read(
        "builtin-interview-81",
        CATEGORY_INTERVIEW,
        "situational",
        "Explain how you would prioritize:",
        "First I would list everything, then I would ask which task matters most to the customer.",
        2,
    ),
    read(
        "builtin-interview-82",
        CATEGORY_INTERVIEW,
        "situational",
        "Explain how you would respond to an angry customer:",
        "I would listen without interrupting, then explain clearly what I can do to put things right.",
        3,
    ),
    open(
        "builtin-interview-83",
        CATEGORY_INTERVIEW,
        "situational",
        "Your manager gives you two urgent tasks at the same time. What do you do?",
        2,
    ),
    open(
        "builtin-interview-84",
        CATEGORY_INTERVIEW,
        "situational",
        "You notice a colleague making a serious mistake. What would you do?",
        3,
    ),
    open(
        "builtin-interview-85",
        CATEGORY_INTERVIEW,
        "situational",
        "A customer asks for something that is against company policy. How do you respond?",
        3,
    ),
    open(
        "builtin-interview-86",
        CATEGORY_INTERVIEW,
        "situational",
        "You are given a task with unclear instructions. What is your first step?",
        2,
    ),
    open(
        "builtin-interview-87",
        CATEGORY_INTERVIEW,
        "situational",
        "In your first week you realize the project you joined is behind schedule. What do you do?",
        3,
    ),
    // ─── Interview: more failure, gaps and change ───────────────────────
    read(
        "builtin-interview-88",
        CATEGORY_INTERVIEW,
        "background",
        "Explain a career change:",
        "I moved into this field because I wanted work where I could see the effect of what I do.",
        3,
    ),
    read(
        "builtin-interview-89",
        CATEGORY_INTERVIEW,
        "background",
        "Explain a gap honestly:",
        "I took a year out to care for a family member, and I kept learning during that time.",
        2,
    ),
    read(
        "builtin-interview-90",
        CATEGORY_INTERVIEW,
        "growth",
        "Describe a skill you are building:",
        "At the moment I am taking an evening course to improve my writing.",
        2,
    ),
    open(
        "builtin-interview-91",
        CATEGORY_INTERVIEW,
        "failure",
        "Describe a decision you regret and what you would do differently.",
        3,
    ),
    open(
        "builtin-interview-92",
        CATEGORY_INTERVIEW,
        "pressure",
        "How do you deal with stress at work?",
        2,
    ),
    open(
        "builtin-interview-93",
        CATEGORY_INTERVIEW,
        "failure",
        "Tell me about a time you received criticism you disagreed with. How did you respond?",
        3,
    ),
    // ─── Interview: more strengths and motivation ───────────────────────
    read(
        "builtin-interview-94",
        CATEGORY_INTERVIEW,
        "strengths",
        "Describe your work style:",
        "I like to plan my week on Monday and check my progress every afternoon.",
        2,
    ),
    read(
        "builtin-interview-95",
        CATEGORY_INTERVIEW,
        "motivation",
        "Say what you value:",
        "I care about doing good work and helping the people around me.",
        1,
    ),
    read(
        "builtin-interview-96",
        CATEGORY_INTERVIEW,
        "motivation",
        "Talk about what motivates you:",
        "What keeps me going is knowing that my work makes the day easier for someone else.",
        2,
    ),
    open(
        "builtin-interview-97",
        CATEGORY_INTERVIEW,
        "strengths",
        "How would your colleagues describe you in three words?",
        2,
    ),
    open(
        "builtin-interview-98",
        CATEGORY_INTERVIEW,
        "motivation",
        "What motivates you to do your best work?",
        2,
    ),
    open(
        "builtin-interview-99",
        CATEGORY_INTERVIEW,
        "motivation",
        "What does a good manager look like to you?",
        2,
    ),
    open(
        "builtin-interview-100",
        CATEGORY_INTERVIEW,
        "motivation",
        "What do you enjoy doing outside of work?",
        1,
    ),
    open(
        "builtin-interview-101",
        CATEGORY_INTERVIEW,
        "motivation",
        "What is the best part of your current job, and what would you change?",
        2,
    ),
    // ─── Interview: more explaining your work ───────────────────────────
    read(
        "builtin-interview-102",
        CATEGORY_INTERVIEW,
        "explaining",
        "Describe a trade-off clearly:",
        "We could have moved faster, but we would have lost quality, so we chose to take our time.",
        3,
    ),
    read(
        "builtin-interview-103",
        CATEGORY_INTERVIEW,
        "explaining",
        "Summarize a result simply:",
        "In short, the new process saves each person about two hours every week.",
        2,
    ),
    open(
        "builtin-interview-104",
        CATEGORY_INTERVIEW,
        "explaining",
        "Describe a process at work that you improved, and how you knew it worked.",
        3,
    ),
    open(
        "builtin-interview-105",
        CATEGORY_INTERVIEW,
        "explaining",
        "Which tools or skills do you use most in your daily work?",
        2,
    ),
    // ─── Interview: more money and benefits ─────────────────────────────
    read(
        "builtin-interview-106",
        CATEGORY_INTERVIEW,
        "salary",
        "Ask about the benefits:",
        "Could you tell me more about the benefits and how time off works?",
        2,
    ),
    read(
        "builtin-interview-107",
        CATEGORY_INTERVIEW,
        "salary",
        "Accept an offer and give a start date:",
        "I am happy to accept, and I could start two weeks after I give notice.",
        3,
    ),
    open(
        "builtin-interview-108",
        CATEGORY_INTERVIEW,
        "salary",
        "What salary are you expecting for this role, and how did you arrive at that figure?",
        3,
    ),
    open(
        "builtin-interview-109",
        CATEGORY_INTERVIEW,
        "salary",
        "What matters to you most in a job besides pay?",
        2,
    ),
    // ─── Interview: culture and ways of working ─────────────────────────
    read(
        "builtin-interview-110",
        CATEGORY_INTERVIEW,
        "culture",
        "Ask about working arrangements:",
        "Is the team mostly in the office, or do people work from home some days?",
        2,
    ),
    read(
        "builtin-interview-111",
        CATEGORY_INTERVIEW,
        "culture",
        "Ask about growth:",
        "What chances are there to learn and grow in this role over the first year?",
        2,
    ),
    open(
        "builtin-interview-112",
        CATEGORY_INTERVIEW,
        "culture",
        "How do you stay organized when you work from home?",
        2,
    ),
    open(
        "builtin-interview-113",
        CATEGORY_INTERVIEW,
        "culture",
        "What kind of company culture helps you do your best work?",
        2,
    ),
    // ─── Interview: more closing ────────────────────────────────────────
    read(
        "builtin-interview-114",
        CATEGORY_INTERVIEW,
        "closing",
        "Thank the interviewer:",
        "Thank you for your time. I really enjoyed our conversation.",
        1,
    ),
    read(
        "builtin-interview-115",
        CATEGORY_INTERVIEW,
        "closing",
        "Ask what the interviewer enjoys:",
        "What do you enjoy most about working here?",
        1,
    ),
    read(
        "builtin-interview-116",
        CATEGORY_INTERVIEW,
        "closing",
        "Ask about your future colleagues:",
        "Could you tell me a little about who I would be working with day to day?",
        2,
    ),
    read(
        "builtin-interview-117",
        CATEGORY_INTERVIEW,
        "closing",
        "Restate your interest:",
        "After hearing more today, I am even more interested in joining the team.",
        2,
    ),
    read(
        "builtin-interview-118",
        CATEGORY_INTERVIEW,
        "closing",
        "Follow up after the interview:",
        "I wanted to thank you again and share one more example of how I could help.",
        3,
    ),
    open(
        "builtin-interview-119",
        CATEGORY_INTERVIEW,
        "closing",
        "The interviewer says there are other strong candidates. Tell them why you should be chosen.",
        3,
    ),
    open(
        "builtin-interview-120",
        CATEGORY_INTERVIEW,
        "closing",
        "You have another offer and need an answer from this company sooner. Call the recruiter and explain.",
        3,
    ),
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn corpus_has_both_categories_in_bulk() {
        let conv = BUILTIN_PROMPTS
            .iter()
            .filter(|p| p.category == CATEGORY_CONVERSATION)
            .count();
        let intv = BUILTIN_PROMPTS
            .iter()
            .filter(|p| p.category == CATEGORY_INTERVIEW)
            .count();
        assert_eq!(conv, 120);
        assert_eq!(intv, 120);
        assert_eq!(conv + intv, BUILTIN_PROMPTS.len());
    }

    #[test]
    fn ids_are_unique() {
        // Seeding is INSERT OR IGNORE keyed on id, so a duplicate would
        // silently drop a prompt rather than fail loudly.
        let ids: HashSet<&str> = BUILTIN_PROMPTS.iter().map(|p| p.id).collect();
        assert_eq!(ids.len(), BUILTIN_PROMPTS.len(), "duplicate prompt id");
    }

    #[test]
    fn ids_follow_the_documented_scheme() {
        for p in BUILTIN_PROMPTS {
            assert!(
                p.id.starts_with(&format!("builtin-{}-", p.category)),
                "{} does not match builtin-{{category}}-{{n}}",
                p.id
            );
        }
    }

    #[test]
    fn no_field_is_blank() {
        for p in BUILTIN_PROMPTS {
            assert!(!p.topic.trim().is_empty(), "{} has no topic", p.id);
            assert!(!p.prompt_text.trim().is_empty(), "{} has no text", p.id);
            if let Some(t) = p.target_text {
                assert!(!t.trim().is_empty(), "{} has a blank target", p.id);
            }
        }
    }

    #[test]
    fn levels_are_in_range() {
        for p in BUILTIN_PROMPTS {
            assert!((1..=3).contains(&p.level), "{} has level {}", p.id, p.level);
        }
    }

    #[test]
    fn every_target_survives_tokenization() {
        // A target made only of punctuation would produce an empty reference
        // and an alignment that scores 100% for saying nothing.
        for p in BUILTIN_PROMPTS {
            let Some(target) = p.target_text else {
                continue;
            };
            assert!(
                !crate::pronounce::tokenize(target).is_empty(),
                "{} tokenizes to nothing",
                p.id
            );
        }
    }

    #[test]
    fn every_target_can_be_matched_by_the_recogniser() {
        // The recogniser spells words with a 26-letter vocabulary: a digit or
        // an accented letter in a target could never be matched, so the
        // prompt would always score as a miss. The same rule guards a user's
        // own prompts (`practice::validate_new_prompt`). "o'clock" is also
        // out: written "o clock" it becomes two words, and "oclock" is not one.
        for p in BUILTIN_PROMPTS {
            let Some(target) = p.target_text else {
                continue;
            };
            for word in crate::pronounce::tokenize(target) {
                assert!(
                    word.chars().all(|c| c.is_ascii_uppercase() || c == '\''),
                    "{}: {word:?} has characters the recogniser cannot produce",
                    p.id
                );
                assert!(
                    word.len() > 1 || word == "A" || word == "I",
                    "{}: stray letter {word:?}",
                    p.id
                );
            }
        }
    }

    #[test]
    fn both_kinds_of_prompt_exist_in_each_category() {
        for category in [CATEGORY_CONVERSATION, CATEGORY_INTERVIEW] {
            let in_cat: Vec<_> = BUILTIN_PROMPTS
                .iter()
                .filter(|p| p.category == category)
                .collect();
            assert!(
                in_cat.iter().any(|p| p.target_text.is_some()),
                "{category} has no scoreable read-aloud prompts"
            );
            assert!(
                in_cat.iter().any(|p| p.target_text.is_none()),
                "{category} has no open-ended prompts"
            );
        }
    }
}
