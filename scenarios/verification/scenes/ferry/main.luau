--!strict

-- 渡口茶棚的同分钟排程与玩家选择。
return function(event: HistoriaEvent, context: HistoriaContext): { HistoriaCommand }
	if event.kind == "ChoiceMade" then
		local staying = event.option == "stay"
		return {
			{ kind = "SetFact", fact = "staying", value = staying },
			{ kind = "AdjustRelationship", person = "host", delta = if staying then 1 else 0 },
			{ kind = "ScheduleEvent", event = "closing", minute = event.minute + 1 },
		}
	end
	if event.event == "arrival" then
		return {
			{ kind = "SetFact", fact = "arrived", value = true },
			{ kind = "RecordMoment", key = "event.arrival" },
			{ kind = "ScheduleEvent", event = "conversation", minute = event.minute },
		}
	end
	if event.event == "conversation" then
		return {
			{ kind = "RecordMoment", key = "event.conversation" },
			{ kind = "OfferChoice", choice = "reply" },
		}
	end
	local ending: string
	if context.facts.staying == true then
		ending = "ending.stay"
	else
		ending = "ending.leave"
	end
	return {
		{ kind = "RecordMoment", key = "event.closing" },
		{ kind = "EndSession", key = ending },
	}
end
