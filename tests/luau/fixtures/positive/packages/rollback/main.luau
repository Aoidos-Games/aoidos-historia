--!strict

-- 前一事件已经写入候选状态，后续非法事实命令必须使整步回滚。
return function(event: HistoriaEvent, _context: HistoriaContext): { HistoriaCommand }
	if event.event == "arrive" then
		return {
			{ kind = "SetFact", fact = "arrived", value = true },
			{ kind = "RecordMoment", key = "moment.arrival" },
		}
	end
	return { { kind = "SetFact", fact = "undeclared", value = true } }
end
