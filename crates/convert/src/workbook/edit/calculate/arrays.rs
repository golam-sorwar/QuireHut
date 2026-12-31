use super::*;
use std::cmp::Ordering;
pub(super) fn compute(name: &str, args: &[Input]) -> Result<Input> {
    let a = args.first().ok_or_else(bad)?;
    let int = |i: usize, d: i64| args.get(i).map_or(Ok(d), Input::integer);
    let flag = |i: usize| args.get(i).map_or(Ok(false), |x| x.single()?.logical());
    let mut out = Vec::new();
    if a.items.len() > 100_000 || a.blanks != 0 {
        return Err(large());
    }
    let mut width = a.width;
    match name {
        "SEQUENCE" if args.len() <= 4 => {
            let rows = a.integer()?;
            let cols = int(1, 1)?;
            if rows <= 0 || cols <= 0 || rows * cols > 10000 {
                return Err(large());
            }
            let start = args.get(2).map_or(Ok(1.), Input::num)?;
            let step = args.get(3).map_or(Ok(1.), Input::num)?;
            width = cols as usize;
            for i in 0..rows * cols {
                out.push(Data::Num(start + step * i as f64).check()?)
            }
        }
        "TRANSPOSE" if args.len() == 1 => {
            width = a.height();
            for col in 0..a.width {
                for r in a.items.chunks(a.width) {
                    out.push(r[col].clone())
                }
            }
        }
        "FILTER" if (2..=3).contains(&args.len()) => {
            let keep = &args[1];
            if keep.width == 1 && keep.height() == a.height() {
                for (r, flag) in a.items.chunks(width).zip(&keep.items) {
                    if flag.logical()? {
                        out.extend_from_slice(r)
                    }
                }
            } else if keep.height() == 1 && keep.width == width {
                width = 0;
                for (i, c) in a.items.iter().enumerate() {
                    if keep.items[i % a.width].logical()? {
                        if i < a.width {
                            width += 1
                        }
                        out.push(c.clone());
                    }
                }
            } else {
                return Err(bad());
            }
            if out.is_empty() {
                return Ok(args
                    .get(2)
                    .cloned()
                    .unwrap_or_else(|| Input::one(Data::Fault("#CALC!"))));
            }
        }
        "SORT" | "UNIQUE" if args.len() <= if name == "SORT" { 4 } else { 3 } => {
            let by_col = flag(if name == "SORT" { 3 } else { 1 })?;
            let items = if by_col {
                compute("TRANSPOSE", std::slice::from_ref(a))?
            } else {
                a.clone()
            };
            let mut rows: Vec<_> = items.items.chunks(items.width).collect();
            if name == "SORT" {
                let index = int(1, 1)?;
                let order = int(2, 1)?;
                if index <= 0 || index as usize > items.width || order.abs() != 1 {
                    return Err(bad());
                }
                let c = index as usize - 1;
                // An order that isn't certain is still a complete one, as sorting needs it.
                let mut certain = Ok(());
                rows.sort_by(|x, y| {
                    let v = x[c].order(&y[c]);
                    if let Err(why) = x[c].sorted(&y[c]) {
                        certain = Err(why);
                    }
                    if order > 0 {
                        v
                    } else {
                        v.reverse()
                    }
                });
                certain?;
            } else {
                let once = flag(2)?;
                let mut count = HashMap::new();
                let key = |row: &[Data]| {
                    row.iter()
                        .map(|d| (d.kind(), d.label().to_lowercase()))
                        .collect::<Vec<_>>()
                };
                for r in &rows {
                    *count.entry(key(r)).or_insert(0) += 1;
                }
                rows.retain(|r| count.remove(&key(r)).is_some_and(|n| !once || n == 1));
            }
            if rows.is_empty() {
                return Ok(Input::one(Data::Fault("#CALC!")));
            }
            for row in rows {
                out.extend_from_slice(row)
            }
            if by_col {
                return compute("TRANSPOSE", &[Input::grid(out, items.width)?]);
            }
        }
        "XLOOKUP" | "XMATCH" => {
            let lookup = name == "XLOOKUP";
            let required = if lookup { 3 } else { 2 };
            let opt = if lookup { 4 } else { 2 };
            if !(required..=opt + 2).contains(&args.len()) {
                return Err(bad());
            }
            let key = a.single()?;
            let list = &args[1];
            let mode = int(opt, 0)?;
            let direction = int(opt + 1, 1)?;
            if list.width > 1 && list.height() > 1 || direction.abs() != 1 || mode.abs() > 1 {
                return Err(bad());
            }
            let vertical = list.width == 1;
            if lookup && ((vertical && args[2].height() != list.height()) || (!vertical && args[2].width != list.width))
            {
                return Err(bad());
            }
            let mut best: Option<usize> = None;
            let mut certain = Ok(());
            let nearer = |best: Option<usize>, item: &Data, side: Ordering| match best {
                Some(b) => Ok::<_, FfError>(item.sorted(&list.items[b])? == side),
                None => Ok(true),
            };
            for i in 0..list.items.len() {
                let j = if direction < 0 { list.items.len() - 1 - i } else { i };
                let item = &list.items[j];
                if let (Some(x), Some(y)) = (item.numeric(), key.numeric()) {
                    if data::near(x, y) {
                        return Err(ranges::unsure());
                    }
                }
                let texts = matches!((item, key), (Data::Text(_), Data::Text(_)));
                if let Some(why) = (mode != 0 && texts).then(|| item.sorted(key).err()).flatten() {
                    certain = Err(why);
                    continue;
                }
                match item.order(key) {
                    Ordering::Equal => {
                        best = Some(j);
                        certain = Ok(());
                        break;
                    }
                    Ordering::Less if mode == -1 && nearer(best, item, Ordering::Greater)? => best = Some(j),
                    Ordering::Greater if mode == 1 && nearer(best, item, Ordering::Less)? => best = Some(j),
                    _ => {}
                }
            }
            certain?;
            let Some(found) = best else {
                return Ok(
                    if lookup { args.get(3).cloned() } else { None }.unwrap_or_else(|| Input::one(Data::Fault("#N/A")))
                );
            };
            if !lookup {
                return Ok(Input::one(Data::Num((found + 1) as f64)));
            }
            let data = &args[2];
            if vertical {
                width = data.width;
                out.extend_from_slice(&data.items[found * width..(found + 1) * width]);
            } else {
                width = 1;
                for row in data.items.chunks(data.width) {
                    out.push(row[found].clone())
                }
            }
        }
        _ => return Err(bad()),
    }
    Input::grid(out, width)
}
