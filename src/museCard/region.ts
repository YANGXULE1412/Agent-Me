// A pair of regional indicators can spell any two letters, including non-regions
// like ZZ. Limit both emoji and explicit codes to assigned ISO 3166-1 alpha-2.
const regions = new Set(`
AD AE AF AG AI AL AM AO AQ AR AS AT AU AW AX AZ BA BB BD BE BF BG BH BI BJ BL BM
BN BO BQ BR BS BT BV BW BY BZ CA CC CD CF CG CH CI CK CL CM CN CO CR CU CV CW CX
CY CZ DE DJ DK DM DO DZ EC EE EG EH ER ES ET FI FJ FK FM FO FR GA GB GD GE GF GG
GH GI GL GM GN GP GQ GR GS GT GU GW GY HK HM HN HR HT HU ID IE IL IM IN IO IQ IR
IS IT JE JM JO JP KE KG KH KI KM KN KP KR KW KY KZ LA LB LC LI LK LR LS LT LU LV
LY MA MC MD ME MF MG MH MK ML MM MN MO MP MQ MR MS MT MU MV MW MX MY MZ NA NC NE
NF NG NI NL NO NP NR NU NZ OM PA PE PF PG PH PK PL PM PN PR PS PT PW PY QA RE RO
RS RU RW SA SB SC SD SE SG SH SI SJ SK SL SM SN SO SR SS ST SV SX SY SZ TC TD TF
TG TH TJ TK TL TM TN TO TR TT TV TW TZ UA UG UM US UY UZ VA VC VE VG VI VN VU WF
WS YE YT ZA ZM ZW
`.trim().split(/\s+/));

// Match the places commonly used in node names. Never infer a region from
// a single Chinese character or a substring of an English word.
const places: [string, RegExp][] = [
  ["HK", /香港|\bhong ?kong\b/],
  ["MO", /澳[门門]|\bmaca[ou]\b/],
  ["TW", /[台臺](?:[湾灣]|北)|高雄|\b(?:taiwan|taipei|kaohsiung)\b/],
  ["CN", /中[国國]|北京|上海|深圳|[广廣]州|杭州|\b(?:china|beijing|shanghai|shenzhen|guangzhou|hangzhou)\b/],
  ["JP", /日本|[东東]京|大阪|横滨|橫濱|名古屋|福[冈岡]|\b(?:japan|tokyo|osaka|yokohama|nagoya|fukuoka)\b/],
  ["SG", /新加坡|星加坡|\bsingapore\b/],
  ["KR", /[韩韓][国國]|南[韩韓]|首[尔爾]|釜山|\b(?:south korea|seoul|busan)\b/],
  ["US", /美[国國东東西]|西雅[图圖]|洛杉[矶磯]|[纽紐][约約]|[旧舊]金山|芝加哥|[达達]拉斯|\b(?:usa|united states|seattle|los angeles|new york|san francisco|chicago|dallas|miami|boston)\b/],
  ["CA", /加拿大|温哥华|溫哥華|多[伦倫]多|蒙特利[尔爾]|\b(?:canada|vancouver|toronto|montreal)\b/],
  ["GB", /英[国國]|[伦倫]敦|曼彻斯特|曼徹斯特|\b(?:uk|united kingdom|great britain|england|london|manchester)\b/],
  ["DE", /德[国國]|法[兰蘭]克福|柏林|慕尼黑|\b(?:germany|frankfurt|berlin|munich)\b/],
  ["FR", /法[国國]|巴黎|\b(?:france|paris)\b/],
  ["NL", /荷[兰蘭]|阿姆斯特丹|\b(?:netherlands|amsterdam)\b/],
  ["AU", /澳大利[亚亞]|澳洲|悉尼|雪梨|墨[尔爾]本|\b(?:australia|sydney|melbourne)\b/],
  ["NZ", /新西[兰蘭]|[纽紐]西[兰蘭]|[奥奧]克[兰蘭]|\b(?:new zealand|auckland)\b/],
  ["IN", /印度(?!尼西)|孟[买買]|新德里|\b(?:india|mumbai|new delhi)\b/],
  ["ID", /印尼|印度尼西[亚亞]|雅加[达達]|\b(?:indonesia|jakarta)\b/],
  ["MY", /[马馬][来來]西[亚亞]|吉隆坡|\b(?:malaysia|kuala lumpur)\b/],
  ["TH", /泰[国國]|曼谷|\b(?:thailand|bangkok)\b/],
  ["VN", /越南|河[内內]|胡志明市|\b(?:vietnam|hanoi|ho chi minh city)\b/],
  ["PH", /菲律[宾賓]|[马馬]尼拉|\b(?:philippines|manila)\b/],
  ["RU", /俄[罗羅]斯|莫斯科|\b(?:russia|moscow)\b/],
  ["TR", /土耳其|伊斯坦布[尔爾]|\b(?:turkey|türkiye|istanbul)\b/],
  ["AE", /阿联酋|阿聯酋|迪拜|杜拜|\b(?:united arab emirates|uae|dubai)\b/],
  ["CH", /瑞士|[苏蘇]黎世|\b(?:switzerland|zurich)\b/],
  ["IT", /[意義]大利|米[兰蘭]|[罗羅][马馬](?!尼)|\b(?:italy|milan|rome)\b/],
  ["RO", /[罗羅][马馬]尼[亚亞]|\b(?:romania|bucharest)\b/],
  ["AT", /[奥奧]地利|[维維]也[纳納]|\b(?:austria|vienna)\b/],
  ["BE", /比利[时時]|布[鲁魯]塞[尔爾]|\b(?:belgium|brussels)\b/],
  ["PL", /波[兰蘭]|[华華]沙|\b(?:poland|warsaw)\b/],
  ["NO", /挪威|[奥奧]斯[陆陸]|\b(?:norway|oslo)\b/],
  ["DK", /丹[麦麥]|哥本哈根|\b(?:denmark|copenhagen)\b/],
  ["ES", /西班牙|[马馬]德里|\b(?:spain|madrid|barcelona)\b/],
  ["SE", /瑞典|斯德哥[尔爾]摩|\b(?:sweden|stockholm)\b/],
  ["FI", /芬[兰蘭]|赫[尔爾]辛基|\b(?:finland|helsinki)\b/],
  ["IE", /[爱愛][尔爾][兰蘭]|都柏林|\b(?:ireland|dublin)\b/],
  ["BR", /巴西|[圣聖]保[罗羅]|\b(?:brazil|s[aã]o paulo)\b/],
  ["MX", /墨西哥|\bmexico\b/],
  ["ZA", /南非|\b(?:south africa|johannesburg|cape town)\b/],
];

/** Use the complete, sanitized node label. Conflicting locations stay unknown. */
export function cardRegion(label: string): string | null {
  const found = new Set<string>();
  const text = label.normalize("NFKC")
    .replace(/\p{Regional_Indicator}{2}/gu, flag => {
      const code = String.fromCharCode(...Array.from(flag, c => c.codePointAt(0)! - 0x1f1e6 + 65));
      if (regions.has(code)) found.add(code);
      return " ";
    })
    .replace(/中[国國]\s*(?:·\s*)?(?=香港|澳[门門]|[台臺][湾灣北])/gu, "")
    .replace(/\bChina\s+(?=Hong ?Kong|Maca[ou]|Taiwan)/gi, "")
    // Common network and traffic labels are not countries.
    .replace(/\b(?:CN2|\d+\s*[KMGT]B)\b/gi, " ");

  // Case-sensitive codes keep incidental words like "in" and "us" out.
  for (const token of text.split(/[^\p{L}\p{N}]+/u)) {
    const code = /^([A-Z]{2})\d{0,3}$/.exec(token)?.[1];
    if (code && regions.has(code)) found.add(code);
  }
  const words = text.toLowerCase().replace(/[^\p{L}]+/gu, " ");
  for (const [code, match] of places) {
    if (match.test(words)) found.add(code);
  }
  return found.size === 1 ? [...found][0] : null;
}
