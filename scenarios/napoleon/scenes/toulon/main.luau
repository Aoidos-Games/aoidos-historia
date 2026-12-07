--!strict

type Attendance = {
	anchorState: string,
	choice: string,
	scene: string,
	arrive: string,
	offer: string,
	away: string,
}

type Appointment = { commander: string, moment: string, comparison: string }
type Resolution = { fact: string, value: string, moment: string }

local attendance: { [string]: Attendance? } = {
	["appointment-desk"] = {
		anchorState = "anchor-artillery-appointment-state",
		choice = "appointment-presence",
		scene = "event.appointment_desk",
		arrive = "report-in",
		offer = "offer-appointment",
		away = "event.appointment_wait",
	},
	["council-door"] = {
		anchorState = "anchor-council-decision-state",
		choice = "council-presence",
		scene = "event.council_door",
		arrive = "enter-council",
		offer = "offer-council",
		away = "event.council_wait",
	},
	["december-desk"] = {
		anchorState = "anchor-december-port-state",
		choice = "december-presence",
		scene = "event.december_desk",
		arrive = "go-to-office",
		offer = "offer-december",
		away = "event.december_wait",
	},
}

local ANCHOR_OPEN = 1
local MINUTES_PER_DAY = 24 * 60

local appointments: { [string]: Appointment? } = {
	["accept-command"] = {
		commander = "napoleon",
		moment = "event.appointment_accepted",
		comparison = "comparison.command_accepted",
	},
	["decline-command"] = {
		commander = "duty-officer",
		moment = "event.appointment_declined",
		comparison = "comparison.command_declined",
	},
	["appointment-missed"] = {
		commander = "duty-officer",
		moment = "event.appointment_missed",
		comparison = "comparison.command_missed",
	},
}

local resolutions: { [string]: Resolution? } = {
	["decision-backed"] = { fact = "council_decision", value = "decision-backed", moment = "event.decision_backed" },
	["decision-adjourned"] = {
		fact = "council_decision",
		value = "decision-adjourned",
		moment = "event.decision_adjourned",
	},
	["council-missed"] = { fact = "council_decision", value = "council-missed", moment = "event.council_missed" },
	["council-delegated"] = {
		fact = "council_decision",
		value = "council-delegated",
		moment = "event.council_delegated",
	},
	["recommendation-signed"] = {
		fact = "december_recommendation",
		value = "recommendation-signed",
		moment = "event.recommendation_signed",
	},
	["talks-requested"] = {
		fact = "december_recommendation",
		value = "talks-requested",
		moment = "event.talks_requested",
	},
	["december-missed"] = {
		fact = "december_recommendation",
		value = "december-missed",
		moment = "event.december_missed",
	},
	["december-delegated"] = {
		fact = "december_recommendation",
		value = "december-delegated",
		moment = "event.december_delegated",
	},
}

local councilComparisons: { [string]: string? } = {
	["decision-backed"] = "comparison.council_backed",
	["decision-adjourned"] = "comparison.council_adjourned",
	["council-missed"] = "comparison.council_missed",
	["council-delegated"] = "comparison.council_delegated",
}

local function conclude(context: HistoriaContext): { HistoriaCommand }
	local facts = context.facts
	local appointmentOutcome = facts.appointment_outcome
	local appointment = if type(appointmentOutcome) == "string" then appointments[appointmentOutcome] else nil
	assert(appointment, "missing Toulon appointment outcome")
	local councilDecision = facts.council_decision
	local councilComparison = if type(councilDecision) == "string" then councilComparisons[councilDecision] else nil
	assert(councilComparison, "missing Toulon council outcome")

	local ending = "ending.historical_course"
	local portComparison = "comparison.port_retaken"
	local portRetaken = true
	local decemberRecommendation = facts.december_recommendation
	if decemberRecommendation == "talks-requested" then
		ending = "ending.truce"
		portComparison = "comparison.port_truce"
		portRetaken = false
	elseif councilDecision == "decision-adjourned" then
		ending = "ending.adjournment"
		portComparison = if decemberRecommendation == "december-missed"
			then "comparison.port_delayed_missed"
			elseif decemberRecommendation == "december-delegated" then "comparison.port_delayed_delegated"
			else "comparison.port_delayed_signed"
		portRetaken = false
	elseif decemberRecommendation == "december-delegated" then
		ending = "ending.other_post"
		portComparison = "comparison.port_delegated"
	elseif decemberRecommendation == "december-missed" then
		ending = "ending.other_signature"
		portComparison = "comparison.port_missed"
	elseif councilDecision == "council-missed" then
		ending = "ending.missed_council"
	end
	return {
		{ kind = "SetFact", fact = "port_in_republican_hands", value = portRetaken },
		{ kind = "RecordMoment", key = appointment.comparison },
		{ kind = "RecordMoment", key = councilComparison },
		{ kind = "RecordMoment", key = portComparison },
		{ kind = "EndSession", key = ending },
	}
end

return function(event: HistoriaEvent, context: HistoriaContext): { HistoriaCommand }
	local stop = attendance[event.event]
	if event.kind == "ChoiceMade" then
		assert(stop and event.choice == stop.choice, "unknown Toulon attendance choice")
		if event.option == stop.arrive then
			return { { kind = "ScheduleEvent", event = stop.offer, minute = event.minute } }
		end
		if event.choice == "appointment-presence" and event.option == "report-in-tomorrow" then
			return {
				{ kind = "RecordMoment", key = "event.appointment_next_morning" },
				{ kind = "ScheduleEvent", event = stop.offer, minute = event.minute + MINUTES_PER_DAY },
			}
		end
		return { { kind = "RecordMoment", key = stop.away } }
	end

	if stop then
		if context.facts[stop.anchorState] ~= ANCHOR_OPEN then
			return {}
		end
		return {
			{ kind = "RecordMoment", key = stop.scene },
			{ kind = "OfferChoice", choice = stop.choice },
		}
	end
	local appointment = appointments[event.event]
	if appointment then
		return {
			{ kind = "SetFact", fact = "artillery_command", value = appointment.commander },
			{ kind = "SetFact", fact = "appointment_outcome", value = event.event },
			{ kind = "RecordMoment", key = appointment.moment },
		}
	end
	local resolution = resolutions[event.event]
	if resolution then
		return {
			{ kind = "SetFact", fact = resolution.fact, value = resolution.value },
			{ kind = "RecordMoment", key = resolution.moment },
		}
	end
	assert(event.event == "chapter-close", "unknown Toulon event")
	return conclude(context)
end
