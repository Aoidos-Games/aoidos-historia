--!strict

local rule: HistoriaRule = function(event: HistoriaEvent, context: HistoriaContext): { HistoriaCommand }
	assert(context.protagonist == "player")
	assert(context.facts.person == "friend" and context.facts.flag == true)
	assert(context.facts.score == -1 and context.facts.absent == nil)
	assert(context.relationships.friend == 7)

	if event.kind == "ScheduledEvent" then
		assert(event.event == "opening" and event.minute == 4 and event.source == nil)
		-- 直接检查运行时载荷是否包含声明之外的字段。
		local fields = (event :: unknown) :: { [string]: unknown }
		assert(rawget(fields, "choice") == nil and rawget(fields, "option") == nil)
		return {
			{ kind = "SetFact", fact = "flag", value = false },
			{ kind = "SetFact", fact = "person", value = "player" },
			{ kind = "SetFact", fact = "score", value = -2147483648 },
			{ kind = "AdjustFact", fact = "score", delta = 2147483647 },
			{ kind = "AdjustRelationship", person = "friend", delta = 2147483647 },
			{ kind = "ScheduleEvent", event = "later", minute = 4294967295 },
			{ kind = "OfferChoice", choice = "decision" },
		}
	end

	assert(event.kind == "ChoiceMade" and event.event == "later" and event.minute == 4294967295)
	assert(event.source == "opening")
	assert(event.choice == "decision" and event.option == "accept")
	return {
		{ kind = "RecordMoment", key = "entry.accepted" },
		{ kind = "EndSession", key = "entry.ended" },
	}
end

return rule
