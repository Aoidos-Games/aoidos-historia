//! 土伦试跑的输入，由行为测试与 Luau 覆盖率共用。

#[derive(Clone, Copy, Debug)]
pub(crate) enum ToulonRoute {
    HistoricalCourse,
    NextMorning,
    DeclinedAppointment,
    MissedAppointment,
    AdjournedAndSigned,
    AdjournedAndMissed,
    RequestedTalks,
    MissedDecember,
    MissedCouncil,
}

pub(crate) const SEED: u64 = 0;

pub(crate) const ROUTES: [ToulonRoute; 9] = [
    ToulonRoute::HistoricalCourse,
    ToulonRoute::NextMorning,
    ToulonRoute::DeclinedAppointment,
    ToulonRoute::MissedAppointment,
    ToulonRoute::AdjournedAndSigned,
    ToulonRoute::AdjournedAndMissed,
    ToulonRoute::RequestedTalks,
    ToulonRoute::MissedDecember,
    ToulonRoute::MissedCouncil,
];

impl ToulonRoute {
    pub(crate) fn choices(self) -> &'static [&'static str] {
        match self {
            Self::HistoricalCourse => &[
                "report-in",
                "accept-post",
                "enter-council",
                "back-decision",
                "go-to-office",
                "sign-recommendation",
            ],
            Self::NextMorning => &[
                "report-in-tomorrow",
                "accept-post",
                "enter-council",
                "back-decision",
                "go-to-office",
                "sign-recommendation",
            ],
            Self::DeclinedAppointment => &["report-in", "decline-post"],
            Self::MissedAppointment => &["wait-with-convoy"],
            Self::AdjournedAndSigned => &[
                "report-in",
                "accept-post",
                "enter-council",
                "seek-adjournment",
                "go-to-office",
                "sign-recommendation",
            ],
            Self::AdjournedAndMissed => &[
                "report-in",
                "accept-post",
                "enter-council",
                "seek-adjournment",
                "stay-at-infirmary",
            ],
            Self::RequestedTalks => &[
                "report-in",
                "accept-post",
                "enter-council",
                "back-decision",
                "go-to-office",
                "request-talks",
            ],
            Self::MissedDecember => &[
                "report-in",
                "accept-post",
                "enter-council",
                "back-decision",
                "stay-at-infirmary",
            ],
            Self::MissedCouncil => &[
                "report-in",
                "accept-post",
                "stay-with-ledger",
                "go-to-office",
                "sign-recommendation",
            ],
        }
    }
}
