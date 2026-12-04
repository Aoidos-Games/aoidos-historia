--!strict

return function(event: HistoriaEvent, context: HistoriaContext): { HistoriaCommand }
	if event.kind == "ChoiceMade" then
		return {
			{ kind = "SetFact", fact = "background", value = event.option },
			{
				kind = "RecordMoment",
				key = if event.option == "porter" then "event.porter_origin" else "event.scribe_origin",
			},
		}
	end
	if event.event == "before_dawn" then
		return {
			{ kind = "RecordMoment", key = "event.before_dawn" },
			{ kind = "OfferChoice", choice = "background" },
		}
	end
	assert(event.event == "gate_opens", "unknown town gate event")
	local isPorter = context.facts.background == "porter"
	return {
		{ kind = "RecordMoment", key = "event.gate_opens" },
		{ kind = "AdjustRelationship", person = "gatekeeper", delta = if isPorter then 2 else 1 },
		{ kind = "RecordMoment", key = if isPorter then "event.unload_grain" else "event.correct_register" },
		{ kind = "EndSession", key = if isPorter then "ending.common_hands" else "ending.kept_record" },
	}
end
