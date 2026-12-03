--!strict
-- 使用具名类型和返回值断言验证 Luau 工具链。

type Score = { base: number, bonus: number }

local function total(score: Score): number
	return score.base + score.bonus
end

assert(total({ base = 10, bonus = 2 }) == 12)
