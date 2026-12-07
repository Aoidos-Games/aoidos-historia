--!strict

return function(event: HistoriaEvent, _context: HistoriaContext): { HistoriaCommand }
	if event.event == "approve-permit" then
		return {
			{ kind = "SetFact", fact = "permit_status", value = "approve-permit" },
			{ kind = "SetFact", fact = "permits_left", value = 0 },
			{ kind = "RecordMoment", key = "moment.approved" },
			{ kind = "DrawEvent", pool = "permit-notice" },
		}
	elseif event.event == "redirect-ferry" then
		return {
			{ kind = "SetFact", fact = "permit_status", value = "redirect-ferry" },
			{ kind = "RecordMoment", key = "moment.redirected" },
		}
	elseif event.event == "miss-ferry" then
		return {
			{ kind = "SetFact", fact = "permit_status", value = "miss-ferry" },
			{ kind = "RecordMoment", key = "moment.missed" },
		}
	elseif event.event == "transfer-shift" then
		return {
			{ kind = "SetFact", fact = "permit_status", value = "transfer-shift" },
			{ kind = "RecordMoment", key = "moment.transferred" },
		}
	elseif event.event == "lose-seal" then
		return {
			{ kind = "SetFact", fact = "has_seal", value = false },
			{ kind = "RecordMoment", key = "moment.lost-seal" },
		}
	elseif event.event == "post-notice" then
		return {
			{ kind = "SetFact", fact = "notice_posted", value = true },
			{ kind = "RecordMoment", key = "moment.notice" },
		}
	end
	return {}
end
