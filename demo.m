% 一维热传导（显式欧拉），只是给高亮看的样例
function u = heat(n, steps, alpha)
    dx = 1 / (n - 1);
    dt = 0.4 * dx^2 / alpha;
    u = zeros(n, 1);
    u(round(n / 2)) = 1;              % 中间一个热源
    for k = 1:steps
        u(2:end-1) = u(2:end-1) + alpha * dt / dx^2 * ...
            (u(3:end) - 2 * u(2:end-1) + u(1:end-2));
    end
    plot(u);
    title("heat, n=" + n);
end
