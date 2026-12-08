--!strict

export type HistoriaFact = boolean | number | string

export type HistoriaEvent =
	{
		read kind: "ScheduledEvent",
		read event: string,
		read minute: number,
		read source: string?,
	}
	| {
		read kind: "ChoiceMade",
		read event: string,
		read minute: number,
		read source: string?,
		read choice: string,
		read option: string,
	}

export type HistoriaContext = {
	read protagonist: string,
	read facts: { read [string]: HistoriaFact? },
	read relationships: { read [string]: number? },
}

export type HistoriaCommand =
	{ kind: "SetFact", fact: string, value: HistoriaFact }
	| { kind: "AdjustFact", fact: string, delta: number }
	| { kind: "AdjustRelationship", person: string, delta: number }
	| { kind: "ScheduleEvent", event: string, minute: number }
	| { kind: "DrawEvent", pool: string }
	| { kind: "OfferChoice", choice: string }
	| { kind: "RecordMoment", key: string }
	| { kind: "EndSession", key: string }

export type HistoriaRule = (event: HistoriaEvent, context: HistoriaContext) -> { HistoriaCommand }
