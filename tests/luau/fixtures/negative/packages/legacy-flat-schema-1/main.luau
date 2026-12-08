--!strict

local rule: HistoriaRule = function(_event: HistoriaEvent, _context: HistoriaContext): { HistoriaCommand }
	return {
		{ kind = "EndSession", key = "entry.start" },
	}
end

return rule
