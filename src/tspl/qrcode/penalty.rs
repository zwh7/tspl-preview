//! 掩码评分（ISO 18004 四条惩罚规则），分数越低越好。

const N1: i32 = 3;
const N2: i32 = 3;
const N3: i32 = 40;
const N4: i32 = 10;

pub fn penalty_score(m: &[Vec<bool>]) -> i32 {
    let size = m.len();
    let mut result = 0;

    // 规则 1 / 3：横向与纵向的连续同色模块及类定位图案
    for y in 0..size {
        let mut run_color = false;
        let mut run_x = 0;
        let mut history = [0usize; 7];
        for x in 0..size {
            if m[y][x] == run_color {
                run_x += 1;
                if run_x == 5 {
                    result += N1;
                } else if run_x > 5 {
                    result += 1;
                }
            } else {
                add_history(run_x, &mut history);
                if !run_color {
                    result += count_patterns(&history) as i32 * N3;
                }
                run_color = m[y][x];
                run_x = 1;
            }
        }
        result += terminate_and_count(run_color, run_x, &mut history, size) as i32 * N3;
    }
    for x in 0..size {
        let mut run_color = false;
        let mut run_y = 0;
        let mut history = [0usize; 7];
        for y in 0..size {
            if m[y][x] == run_color {
                run_y += 1;
                if run_y == 5 {
                    result += N1;
                } else if run_y > 5 {
                    result += 1;
                }
            } else {
                add_history(run_y, &mut history);
                if !run_color {
                    result += count_patterns(&history) as i32 * N3;
                }
                run_color = m[y][x];
                run_y = 1;
            }
        }
        result += terminate_and_count(run_color, run_y, &mut history, size) as i32 * N3;
    }

    // 规则 2：2×2 同色块
    for y in 0..size - 1 {
        for x in 0..size - 1 {
            let c = m[y][x];
            if c == m[y][x + 1] && c == m[y + 1][x] && c == m[y + 1][x + 1] {
                result += N2;
            }
        }
    }

    // 规则 4：深色模块比例
    let dark: usize = m.iter().map(|row| row.iter().filter(|&&c| c).count()).sum();
    let total = size * size;
    let k = (dark * 20).abs_diff(total * 10).div_ceil(total) as i32 - 1;
    result += k * N4;
    result
}

fn add_history(run_length: usize, history: &mut [usize; 7]) {
    let run_length = if run_length >= 7 { 0 } else { run_length };
    history.copy_within(0..6, 1);
    history[0] = run_length;
}

fn count_patterns(h: &[usize; 7]) -> usize {
    let n = h[1];
    let core = n > 0 && h[2] == n && h[3] == n * 3 && h[4] == n && h[5] == n;
    usize::from(core && h[0] >= n * 4 && h[6] >= n)
        + usize::from(core && h[6] >= n * 4 && h[0] >= n)
}

fn terminate_and_count(run_color: bool, run_length: usize, history: &mut [usize; 7], size: usize) -> usize {
    let mut run_length = run_length;
    if run_color {
        add_history(run_length, history);
        run_length = 0;
    }
    run_length += size;
    add_history(run_length, history);
    count_patterns(history)
}
