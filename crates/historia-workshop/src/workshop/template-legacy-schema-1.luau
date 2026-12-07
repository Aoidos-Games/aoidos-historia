--!strict

-- 工作坊生成的双选项故事规则。
return function(event: HistoriaEvent, _context: HistoriaContext): { HistoriaCommand }
	if event.kind == "ChoiceMade" then
		if event.option == "left" then
			return { { kind = "EndSession", key = "ending.left" } }
		end
		return { { kind = "EndSession", key = "ending.right" } }
	end
	return {
		{ kind = "RecordMoment", key = "event.opening" },
		{ kind = "OfferChoice", choice = "reply" },
	}
end
