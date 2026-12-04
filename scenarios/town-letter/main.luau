--!strict

return function(event: HistoriaEvent, context: HistoriaContext): { HistoriaCommand }
	if event.kind == "ChoiceMade" then
		if event.option == "deliver" then
			return {
				{ kind = "SetFact", fact = "carried", value = true },
				{ kind = "RecordMoment", key = "event.deliver" },
			}
		end
		return {
			{ kind = "AdjustRelationship", person = "neighbor", delta = 1 },
			{ kind = "RecordMoment", key = "event.delegate" },
		}
	end
	if event.event == "morning" then
		return {
			{ kind = "RecordMoment", key = "event.morning" },
			{ kind = "OfferChoice", choice = "delivery" },
		}
	elseif event.event == "neighbor_offer" then
		return {
			{ kind = "SetFact", fact = "knows_ford", value = true },
			{ kind = "RecordMoment", key = "event.ford" },
		}
	elseif event.event == "flood" then
		return {
			{ kind = "RecordMoment", key = "event.flood" },
			{ kind = "DrawEvent", pool = "ferry-news" },
		}
	elseif event.event == "ferry_tip" then
		return { { kind = "RecordMoment", key = "event.tip" } }
	elseif event.event == "ferry_departure" then
		return {
			{ kind = "RecordMoment", key = if context.facts.carried then "event.board" else "event.watch" },
			{ kind = "ScheduleEvent", event = "evening", minute = event.minute + 120 },
		}
	end
	return {
		{ kind = "EndSession", key = if context.facts.knows_ford then "ending.ford" else "ending.ferry" },
	}
end
