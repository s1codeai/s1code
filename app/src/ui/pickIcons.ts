import { icons } from "./icons";
import anchor from "../../assets/icons/picks/anchor.svg";
import bag from "../../assets/icons/picks/bag.svg";
import bank from "../../assets/icons/picks/bank.svg";
import book from "../../assets/icons/picks/book.svg";
import box from "../../assets/icons/picks/box.svg";
import briefcase from "../../assets/icons/picks/briefcase.svg";
import bug from "../../assets/icons/picks/bug.svg";
import bulb from "../../assets/icons/picks/bulb.svg";
import calendar from "../../assets/icons/picks/calendar.svg";
import camera from "../../assets/icons/picks/camera.svg";
import cap from "../../assets/icons/picks/cap.svg";
import card from "../../assets/icons/picks/card.svg";
import chip from "../../assets/icons/picks/chip.svg";
import clock from "../../assets/icons/picks/clock.svg";
import compass from "../../assets/icons/picks/compass.svg";
import cup from "../../assets/icons/picks/cup.svg";
import database from "../../assets/icons/picks/database.svg";
import drop from "../../assets/icons/picks/drop.svg";
import film from "../../assets/icons/picks/film.svg";
import flag from "../../assets/icons/picks/flag.svg";
import flame from "../../assets/icons/picks/flame.svg";
import flask from "../../assets/icons/picks/flask.svg";
import gamepad from "../../assets/icons/picks/gamepad.svg";
import gauge from "../../assets/icons/picks/gauge.svg";
import ghost from "../../assets/icons/picks/ghost.svg";
import gift from "../../assets/icons/picks/gift.svg";
import headphones from "../../assets/icons/picks/headphones.svg";
import heart from "../../assets/icons/picks/heart.svg";
import home from "../../assets/icons/picks/home.svg";
import image from "../../assets/icons/picks/image.svg";
import key from "../../assets/icons/picks/key.svg";
import layout from "../../assets/icons/picks/layout.svg";
import leaf from "../../assets/icons/picks/leaf.svg";
import link from "../../assets/icons/picks/link.svg";
import lock from "../../assets/icons/picks/lock.svg";
import mail from "../../assets/icons/picks/mail.svg";
import megaphone from "../../assets/icons/picks/megaphone.svg";
import mic from "../../assets/icons/picks/mic.svg";
import moon from "../../assets/icons/picks/moon.svg";
import mountain from "../../assets/icons/picks/mountain.svg";
import music from "../../assets/icons/picks/music.svg";
import note from "../../assets/icons/picks/note.svg";
import people from "../../assets/icons/picks/people.svg";
import phone from "../../assets/icons/picks/phone.svg";
import place from "../../assets/icons/picks/place.svg";
import plug from "../../assets/icons/picks/plug.svg";
import rocket from "../../assets/icons/picks/rocket.svg";
import send from "../../assets/icons/picks/send.svg";
import server from "../../assets/icons/picks/server.svg";
import shapes from "../../assets/icons/picks/shapes.svg";
import sun from "../../assets/icons/picks/sun.svg";
import target from "../../assets/icons/picks/target.svg";
import trend from "../../assets/icons/picks/trend.svg";
import trophy from "../../assets/icons/picks/trophy.svg";
import umbrella from "../../assets/icons/picks/umbrella.svg";

export const pickIcons = {
  layers: { src: icons.project, en: "Layers", zh: "叠层", words: "默认 project layers 综合" },
  bolt: { src: icons.zap, en: "Bolt", zh: "闪电", words: "性能 速度 启动 快 优化 performance speed fast" },
  gauge: { src: gauge, en: "Gauge", zh: "仪表", words: "性能 测量 监控 指标 performance metrics monitor" },
  trend: { src: trend, en: "Trend", zh: "趋势", words: "增长 分析 数据 舆情 行情 股票 growth trend analytics" },
  rocket: { src: rocket, en: "Rocket", zh: "火箭", words: "发布 上线 版本 release launch ship deploy" },
  flag: { src: flag, en: "Flag", zh: "旗帜", words: "里程碑 目标 milestone goal" },
  target: { src: target, en: "Target", zh: "靶心", words: "目标 重点 计划 goal focus target" },
  box: { src: box, en: "Box", zh: "盒子", words: "安装包 打包 依赖 组件 package bundle dependency" },
  bug: { src: bug, en: "Bug", zh: "虫子", words: "缺陷 修复 问题 错误 bug fix issue" },
  code: { src: icons.code, en: "Code", zh: "代码", words: "编程 重构 前端 开发 code refactor dev" },
  terminal: { src: icons.terminal, en: "Terminal", zh: "终端", words: "命令行 脚本 shell terminal cli script" },
  database: { src: database, en: "Database", zh: "数据库", words: "数据 存储 后端 迁移 database storage data migration" },
  server: { src: server, en: "Server", zh: "服务器", words: "运维 后端 部署 主机 server ops backend host" },
  chip: { src: chip, en: "Chip", zh: "芯片", words: "硬件 模型 算力 chip hardware cpu model" },
  shield: { src: icons.shield, en: "Shield", zh: "盾牌", words: "安全 权限 漏洞 security auth" },
  lock: { src: lock, en: "Lock", zh: "锁", words: "安全 加密 登录 隐私 lock security privacy login" },
  key: { src: key, en: "Key", zh: "钥匙", words: "密钥 账号 令牌 key account token api" },
  globe: { src: icons.web, en: "Globe", zh: "地球", words: "网站 官网 国际化 网络 web site i18n network" },
  link: { src: link, en: "Link", zh: "链接", words: "集成 接口 连接 link integration api" },
  plug: { src: plug, en: "Plug", zh: "插头", words: "插件 集成 扩展 plugin extension integration" },
  phone: { src: phone, en: "Phone", zh: "手机", words: "移动端 mobile ios android app" },
  shapes: { src: shapes, en: "Shapes", zh: "形状", words: "设计 组件 界面 design ui component" },
  palette: { src: icons.appearance, en: "Palette", zh: "调色板", words: "设计 主题 颜色 视觉 design theme color" },
  layout: { src: layout, en: "Layout", zh: "版面", words: "界面 网页 布局 layout ui page" },
  hammer: { src: icons.tool, en: "Hammer", zh: "锤子", words: "工具 构建 维护 tool build maintain" },
  flask: { src: flask, en: "Flask", zh: "烧瓶", words: "实验 测试 研究 test experiment research lab" },
  bulb: { src: bulb, en: "Bulb", zh: "灯泡", words: "想法 创意 灵感 idea" },
  book: { src: book, en: "Book", zh: "书", words: "文档 知识库 学习 docs knowledge read" },
  cap: { src: cap, en: "Cap", zh: "学位帽", words: "学习 课程 教程 论文 learn course thesis" },
  note: { src: note, en: "Note", zh: "便签", words: "笔记 写作 草稿 note writing draft" },
  calendar: { src: calendar, en: "Calendar", zh: "日历", words: "日程 会议 周报 calendar meeting weekly" },
  clock: { src: clock, en: "Clock", zh: "时钟", words: "定时 历史 工时 clock time schedule" },
  mail: { src: mail, en: "Mail", zh: "信封", words: "邮件 通知 客服 mail email support" },
  megaphone: { src: megaphone, en: "Megaphone", zh: "喇叭", words: "宣传 营销 公告 marketing announce" },
  people: { src: people, en: "People", zh: "人群", words: "团队 用户 社区 team users community" },
  briefcase: { src: briefcase, en: "Briefcase", zh: "公文包", words: "工作 客户 商务 work business client" },
  bank: { src: bank, en: "Bank", zh: "银行", words: "金融 财务 法律 finance bank legal" },
  card: { src: card, en: "Card", zh: "银行卡", words: "支付 订阅 账单 payment billing subscription" },
  bag: { src: bag, en: "Bag", zh: "购物袋", words: "电商 商店 订单 shop store order" },
  gift: { src: gift, en: "Gift", zh: "礼物", words: "活动 福利 gift event" },
  camera: { src: camera, en: "Camera", zh: "相机", words: "照片 截图 photo camera" },
  image: { src: image, en: "Picture", zh: "图片", words: "素材 图像 image asset picture" },
  film: { src: film, en: "Film", zh: "影片", words: "视频 剪辑 动画 video film animation" },
  mic: { src: mic, en: "Microphone", zh: "麦克风", words: "语音 播客 录音 voice podcast audio" },
  music: { src: music, en: "Music", zh: "音符", words: "音乐 音频 music audio" },
  headphones: { src: headphones, en: "Headphones", zh: "耳机", words: "客服 音频 support audio listen" },
  gamepad: { src: gamepad, en: "Gamepad", zh: "手柄", words: "游戏 game play" },
  home: { src: home, en: "Home", zh: "房子", words: "主页 家 装修 home house" },
  place: { src: place, en: "Place", zh: "地点", words: "地图 旅行 位置 map travel place" },
  compass: { src: compass, en: "Compass", zh: "指南针", words: "调研 方向 探索 explore research direction" },
  send: { src: send, en: "Paper plane", zh: "纸飞机", words: "消息 机器人 出行 send message bot travel" },
  mountain: { src: mountain, en: "Mountain", zh: "山", words: "户外 长期 mountain outdoor" },
  sun: { src: sun, en: "Sun", zh: "太阳", words: "早报 天气 sun morning weather" },
  moon: { src: moon, en: "Moon", zh: "月亮", words: "夜间 睡眠 moon night" },
  flame: { src: flame, en: "Flame", zh: "火焰", words: "热点 紧急 hot urgent" },
  drop: { src: drop, en: "Drop", zh: "水滴", words: "环境 健康 water health" },
  leaf: { src: leaf, en: "Leaf", zh: "叶子", words: "环保 自然 健康 nature green health" },
  heart: { src: heart, en: "Heart", zh: "爱心", words: "收藏 健康 公益 heart health love" },
  star: { src: icons.favorite, en: "Star", zh: "星星", words: "重点 收藏 star favorite" },
  trophy: { src: trophy, en: "Trophy", zh: "奖杯", words: "竞赛 排行 contest ranking win" },
  cup: { src: cup, en: "Cup", zh: "咖啡", words: "日常 生活 休息 coffee daily life" },
  umbrella: { src: umbrella, en: "Umbrella", zh: "雨伞", words: "兜底 备份 保险 backup insurance rain" },
  anchor: { src: anchor, en: "Anchor", zh: "船锚", words: "容器 稳定 docker container stable" },
  ghost: { src: ghost, en: "Ghost", zh: "幽灵", words: "有趣 副业 fun side" },
};

export type PickIconName = keyof typeof pickIcons;
