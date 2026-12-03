--!strict
-- 保留一个未使用局部变量，验证 lint 警告以错误退出。

local ignored = 1
return 2
