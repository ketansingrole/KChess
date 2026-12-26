use super::{Argument, Count, Message, arguments, format};

labels! {
    A_FEW_WORDS_FOR_THE_LEADERS = "teams-a-few-words-for-the-leaders";
    PASSWORD_IF_ANY = "teams-password-if-any";
    JOIN = "teams-join";
    ASK_TO_JOIN = "teams-ask-to-join";
    MESSAGE_TO_THE_LEADERS = "teams-message-to-the-leaders";
    TEAM_PASSWORD = "teams-team-password";
    WRITE_A_MESSAGE = "teams-write-a-message";
    SEND_TO_EVERY_MEMBER = "teams-send-to-every-member";
    SEND = "teams-send";
    MESSAGE = "teams-message";
    SEARCH_TEAMS = "teams-search-teams";
    YOUR_TEAMS = "teams-your-teams";
    LOADING = "teams-loading";
    YOU_ARE_NOT_IN_A_TEAM_YET = "teams-you-are-not-in-a-team-yet";
    MESSAGES_HEADING = "teams-messages";
    POPULAR_TEAMS = "teams-popular-teams";
    TEAMS_FOUND = "teams-teams-found";
    NO_TEAMS_FOUND = "teams-no-teams-found";
    LEAVE_2 = "teams-leave-2";
    REMOVE_2 = "teams-remove-2";
    MESSAGE_MEMBERS = "teams-message-members";
    REQUEST_SENT = "teams-request-sent";
    JOIN_REQUESTS = "teams-join-requests";
    NO_REQUESTS = "teams-no-requests";
    ACCEPT = "teams-accept";
    DECLINE = "teams-decline";
    NO_TOURNAMENTS = "teams-no-tournaments";
    MEMBERS = "teams-members";
    NO_MEMBERS_TO_SHOW = "teams-no-members-to-show";
}

messages! {
    fn connect_again_to_allow_joining_teams(account: impl Argument) = "teams-connect-again-to-allow-joining-teams";
    fn all_of_get_this_message_on(nb_members: impl Argument, name: impl Argument) = "teams-all-of-get-this-message-on";
    fn message_sent_to(name: impl Argument) = "teams-message-sent-to";
    fn connect_again_to_allow_messaging_your(account: impl Argument) = "teams-connect-again-to-allow-messaging-your";
    fn connect_again_to_allow_reading_your(account: impl Argument) = "teams-connect-again-to-allow-reading-your";
    fn request_sent_to(name: impl Argument) = "teams-request-sent-to";
    fn you_joined(name: impl Argument) = "teams-you-joined";
    fn leave(name: impl Argument) = "teams-leave";
    fn leaves_the_team_on_lichess(account: impl Argument) = "teams-leaves-the-team-on-lichess";
    fn you_left(name: impl Argument) = "teams-you-left";
    fn remove(name: impl Argument) = "teams-remove";
    fn leaves_on_lichess(name: impl Argument, name2: impl Argument) = "teams-leaves-on-lichess";
    fn connect_again_to_allow_taking_part(account: impl Argument) = "teams-connect-again-to-allow-taking-part";
    fn led_by(join: impl Argument) = "teams-led-by";
    fn joined(at: impl Argument) = "teams-joined";
    fn remove_3(name: impl Argument) = "teams-remove-3";
    fn members_count(count: Count) = "teams-members-count";
    fn join_3(name: impl Argument) = "teams-join-3";
}
